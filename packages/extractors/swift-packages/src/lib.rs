//! The core of the `swift-package-dependencies` built-in, public so a team composes its own package conventions on top
//! of it rather than fork it: a Swift package's graph, its products and targets, what each target depends on, and the
//! packages it uses with the versions `Package.resolved` pins. It reads `Package.swift` without running it by default
//! ([`statically`]); SwiftPM's own evaluation (`swift package dump-package`, with trust) is opt-in, and dump-package
//! output generated elsewhere can be imported.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Dependencies`]: [`PASS_PACKAGES`] reads the root
//! package and every local package it depends on inside the project ([`read`]), [`PASS_PINS`] reads its
//! `Package.resolved`, [`PASS_GRAPH`] draws each package's targets and products, what each target depends on and the
//! external packages they come from, and [`PASS_LIMITATIONS`] says which version-specific manifests a static read left
//! out. A team's conventions are passes of its own: one before [`PASS_GRAPH`] can change the manifests it draws
//! (leave out its test targets, say); one after it can draw what its conventions mean (which team owns a target, a
//! layer its directories encode) with IDs of its own. [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_swift_packages::{PASS_GRAPH, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // The package's test targets aren't part of what it ships.
//!     let shipped = Pass::new("shipped", |dependencies| {
//!         for package in &mut dependencies.packages {
//!             package.manifest.targets.retain(|target| target.kind != "test");
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_swift_packages::main(defaults().before(PASS_GRAPH, [shipped]))
//! }
//! ```

mod constants;
mod graph;
mod packages;
mod passes;

pub use constants::{
    AUTHORITATIVE, DEPENDS_ON, EXTERNAL_PACKAGE, EXTRACTOR, INCLUDES, MANIFEST, PASS_GRAPH, PASS_LIMITATIONS, PASS_PACKAGES, PASS_PINS,
    PREFIX, PRODUCT, RESOLVED, SCHEMA, TARGET, VARIANT_EXTENSION, VARIANT_PREFIX,
};
pub use graph::{product_id, target_id};
pub use packages::{Mode, Package, Read, dumped, join, limitations, local_dir, mode, read, statically};
pub use passes::{Pass, Passes, defaults};
pub use projections_extractor_swift_support::Pin;
pub use projections_extractor_swift_support::manifest::{
    Condition, Dependency, DependencyKind, Manifest, Product, Requirement, Source, Target, TargetDependency,
};
pub use projections_extractor_swift_support::packages::id as external_id;

use anyhow::Result;
use projections_extractor_sdk::{Context, extraction, input, repository_path};
use serde_json::{Value, json};
use std::process::ExitCode;

/// Whether a definition with `inputs` requires `--trust`: only `swift package dump-package` runs anything, as it
/// compiles and runs the manifest.
pub fn requires_trust(inputs: &Value) -> bool {
    inputs.get("manifest").and_then(Value::as_str) == Some("dump-package")
}

/// What passes share: the revision they read, its packages and pins, and the entities, relationships, unresolved
/// dependencies and limitations they draw.
pub struct Dependencies<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The root package's project-relative directory (`inputs.root`), by [`PASS_PACKAGES`].
    pub root: String,
    /// How the manifests are read, by [`PASS_PACKAGES`].
    pub mode: Mode,
    /// Whether the revision has the root package (or the dump-package output it imports), by [`PASS_PACKAGES`]. A
    /// revision without it (before it was added) has no graph, and the passes after it draw nothing.
    pub present: bool,
    /// The root package, then each local package it depends on, by [`PASS_PACKAGES`]. A pass before [`PASS_GRAPH`] can
    /// change their manifests, leave packages out or add some.
    pub packages: Vec<Package>,
    /// The root package's `Package.resolved`, when the revision has one, by [`PASS_PINS`].
    pub resolved: Option<String>,
    /// The versions it pins, by [`PASS_PINS`].
    pub pins: Vec<Pin>,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`], each sorted by ID. A relationship drawn twice is
    /// kept once.
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// `[from ID, name]` for each target dependency, or product target, that names nothing the manifests declare, by
    /// [`PASS_GRAPH`].
    pub unresolved: Vec<Value>,
    /// `metadata.limitations`, by [`PASS_LIMITATIONS`].
    pub limitations: Vec<String>,
}

impl<'c> Dependencies<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Dependencies {
            cx,
            root: String::new(),
            mode: Mode::Static,
            present: false,
            packages: vec![],
            resolved: None,
            pins: vec![],
            entities: vec![],
            relationships: vec![],
            unresolved: vec![],
            limitations: vec![],
        }
    }

    /// The packages pass: the root directory and how to read its manifests ([`mode`]), whether the revision has the
    /// package, and the packages [`read`] finds.
    pub fn read_packages(&mut self) -> Result<()> {
        let definition = self.cx.definition();
        self.root = repository_path(input(definition, "root", Some("."))?)?;
        self.mode = mode(definition)?;
        let declared = match &self.mode {
            Mode::Imported(path) => path.clone(),
            _ => join(&self.root, MANIFEST),
        };
        self.present = self.cx.subject_exists(&declared)?;
        if self.present {
            self.packages = read(self.cx, &self.root, &self.mode)?;
        }
        Ok(())
    }

    /// The pins pass: the versions the root package's `Package.resolved` pins, when the revision has one.
    pub fn read_pins(&mut self) -> Result<()> {
        let resolved = join(&self.root, RESOLVED);
        if self.present && self.cx.exists(&resolved)? {
            self.pins = projections_extractor_swift_support::resolved::read(&self.cx.read_json(&resolved)?)?;
            self.resolved = Some(resolved);
        }
        Ok(())
    }

    /// The graph pass: each package's targets and products, the targets each product includes, what each target
    /// depends on, and the external packages they come from, with what [`Dependencies::pins`] pins.
    pub fn draw(&mut self) {
        if !self.present {
            return;
        }
        let graph = graph::Graph::build(&self.packages, &self.pins);
        self.entities.extend(graph.entities);
        self.relationships.extend(graph.relationships);
        self.unresolved.extend(graph.unresolved);
    }

    /// The limitations pass: the version-specific manifests each statically read package also has ([`limitations`]).
    pub fn limit(&mut self) -> Result<()> {
        if self.present {
            self.limitations.extend(limitations(self.cx, &self.packages)?);
        }
        Ok(())
    }

    /// Adds an entity of `kind`, as the built-in draws them, with what the manifests declare's confidence. An
    /// extension's entities use an ID prefix of its own, never [`PREFIX`].
    pub fn add_entity(&mut self, id: &str, kind: &str, label: &str, data: Value) {
        self.entities
            .push(json!({"id": id, "kind": kind, "label": label, "data": data, "confidence": AUTHORITATIVE}));
    }

    /// Adds a relationship of `kind` from `from` to `to`, as the built-in draws them.
    pub fn link(&mut self, kind: &str, from: &str, to: &str) {
        self.relationships.push(projections_extractor_sdk::relationship(kind, from, to));
    }

    /// The entity with `id`, to change.
    pub fn entity(&mut self, id: &str) -> Option<&mut Value> {
        self.entities.iter_mut().find(|entity| entity["id"] == id)
    }

    /// The extraction: its entities, its relationships (each once), and its metadata: the packages read, the
    /// `Package.resolved` read (when the revision has the package), the dependencies that resolve to nothing and the
    /// limitations.
    pub fn into_extraction(self) -> Value {
        let mut metadata = json!({
            "packages": self.packages.iter().map(Package::describe).collect::<Vec<_>>(),
            "unresolved": self.unresolved,
        });
        if self.present {
            metadata["resolved"] = json!(self.resolved);
        }
        if !self.limitations.is_empty() {
            metadata["limitations"] = json!(self.limitations);
        }
        extraction(
            SCHEMA,
            self.entities,
            projections_extractor_sdk::unique_relationships(self.relationships),
            Some(metadata),
        )
    }
}

/// The extraction `passes` make of the revision `cx` examines.
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut dependencies = Dependencies::new(cx);
    for pass in &passes.0 {
        pass.run(&mut dependencies)?;
    }
    Ok(dependencies.into_extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]). The built-in is `main(defaults())`.
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}

#[cfg(test)]
mod tests;
