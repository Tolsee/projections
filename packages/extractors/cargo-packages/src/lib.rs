//! The core of the `cargo-dependencies` built-in, public so a team composes its own dependency conventions on top of it
//! rather than fork it: a Cargo workspace's resolved package graph, direct and transitive, from `cargo metadata`. It
//! imports the metadata the definition names, or runs the repository's own Cargo (with trust) against the lockfile the
//! revision holds ([`resolve`]).
//!
//! The built-in is [`defaults`], a composition of named passes over [`Dependencies`]: [`PASS_METADATA`] imports or
//! resolves the metadata, [`PASS_PACKAGES`] reads its packages with their stable IDs, what each depends on and the
//! workspace's members ([`model`]), and [`PASS_GRAPH`] draws them. A team's conventions are passes of its own: one
//! before [`PASS_GRAPH`] can leave packages out (its internal tooling crates, say), with every dependency on them; one
//! after it can draw what its conventions mean (which team owns a crate, a registry of its own) with IDs of its own.
//! [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_cargo_packages::{PASS_GRAPH, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // The workspace's `xtask` crate builds it; it isn't part of what it ships.
//!     let shipped = Pass::new("shipped", |dependencies| {
//!         dependencies.packages.retain(|package| package.name != "xtask");
//!         Ok(())
//!     });
//!     projections_extractor_cargo_packages::main(defaults().before(PASS_GRAPH, [shipped]))
//! }
//! ```

mod constants;
mod model;
mod passes;
mod resolve;

pub use constants::{
    APPROXIMATE, AUTHORITATIVE, DEPENDS_ON, EXTRACTOR, LOCAL, LOCKFILE, LOCKFILE_PATH_SINCE, MANIFEST, METADATA_VERSION, NORMAL, PACKAGE,
    PASS_GRAPH, PASS_METADATA, PASS_PACKAGES, PREFIX, RESOLVE, SCHEMA, SOURCE, UNLOCKED,
};
pub use model::{Dependency, Kind, Model, Package, compatible_line, model, package_ids, source_identity, workspace_relative};
pub use passes::{Pass, Passes, defaults};
pub use resolve::{resolve, revision_lockfile};

use anyhow::Result;
use projections_extractor_sdk::{Context, extraction, input, key, path, read_json, relationship, unique_relationships};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::process::ExitCode;

/// Whether a definition with `inputs` requires `--trust`: importing metadata reads a file; resolving runs Cargo, which
/// reads the repository's configuration and build scripts' manifests.
pub fn requires_trust(inputs: &Value) -> bool {
    inputs.get("metadataPath").is_none()
}

/// What passes share: the revision they read, its cargo metadata, the packages and dependencies it describes, and the
/// entities, relationships and limitations they draw.
pub struct Dependencies<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// Whether the revision has the metadata or manifest the definition names, by [`PASS_METADATA`]. A revision without
    /// it (before it was added) has no packages, and the passes after it draw nothing.
    pub present: bool,
    /// The `cargo metadata --format-version 1` document, imported or resolved, by [`PASS_METADATA`].
    pub metadata: Value,
    /// Each resolved package, by [`PASS_PACKAGES`]. A pass before [`PASS_GRAPH`] can leave packages out, which leaves
    /// out every dependency from or to them, or change them.
    pub packages: Vec<Package>,
    /// Each package's dependencies, by [`PASS_PACKAGES`].
    pub dependencies: Vec<Dependency>,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`]. A relationship drawn twice is kept once.
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// `metadata.limitations`, by [`PASS_METADATA`]: what every resolve graph is, and whether the registry chose
    /// versions at extraction time.
    pub limitations: Vec<String>,
}

impl<'c> Dependencies<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Dependencies {
            cx,
            present: false,
            metadata: Value::Null,
            packages: vec![],
            dependencies: vec![],
            entities: vec![],
            relationships: vec![],
            limitations: vec![],
        }
    }

    /// The metadata pass: the metadata `inputs.metadataPath` names, or Cargo's for `inputs.manifestPath` (default
    /// `Cargo.toml`), run with `inputs.cargoPath` (default `cargo`) and trust ([`resolve`]), with its limitations.
    pub fn read_metadata(&mut self) -> Result<()> {
        let (cx, definition) = (self.cx, self.cx.definition());
        let imported = definition["inputs"].get("metadataPath").is_some();
        let declared = if imported {
            input(definition, "metadataPath", None)?
        } else {
            input(definition, "manifestPath", Some(MANIFEST))?
        };
        self.present = cx.subject_exists(declared)?;
        if !self.present {
            return Ok(());
        }
        self.limitations.push(RESOLVE.to_owned());
        if imported {
            self.metadata = read_json(cx.root(), declared)?;
        } else {
            let manifest = path(cx.root(), declared, false, false)?;
            let (metadata, limitation) = resolve(cx, &manifest, input(definition, "cargoPath", Some("cargo"))?)?;
            self.metadata = metadata;
            self.limitations.extend(limitation);
        }
        Ok(())
    }

    /// The packages pass: the metadata's packages and dependencies ([`model`]).
    pub fn read_packages(&mut self) -> Result<()> {
        if self.present {
            let Model { packages, dependencies } = model(&self.metadata)?;
            (self.packages, self.dependencies) = (packages, dependencies);
        }
        Ok(())
    }

    /// The graph pass: each package, with its name, version, source and whether the workspace has it, and each
    /// dependency between two of them, with its name and kinds.
    pub fn draw(&mut self) {
        for package in &self.packages {
            let data =
                json!({"name": package.name, "version": package.version, "source": package.source, "workspaceMember": package.member});
            self.entities.push(entity(&package.id, PACKAGE, &package.name, data));
        }
        let drawn: BTreeSet<&str> = self.packages.iter().map(|package| package.id.as_str()).collect();
        for dependency in &self.dependencies {
            if !drawn.contains(dependency.from.as_str()) || !drawn.contains(dependency.to.as_str()) {
                continue;
            }
            let mut edge = relationship(DEPENDS_ON, &dependency.from, &dependency.to);
            edge["id"] = json!(key(&[DEPENDS_ON, &dependency.from, &dependency.to, &dependency.name]));
            edge["data"] = json!({"name": dependency.name, "kinds": dependency.kinds.iter().map(Kind::to_json).collect::<Vec<_>>()});
            self.relationships.push(edge);
        }
    }

    /// Adds an entity of `kind`, as the built-in draws them, with what Cargo resolved's confidence. An extension's
    /// entities use an ID prefix of its own, never [`PREFIX`].
    pub fn add_entity(&mut self, id: &str, kind: &str, label: &str, data: Value) {
        self.entities.push(entity(id, kind, label, data));
    }

    /// Adds a relationship of `kind` from `from` to `to`, as the built-in draws them.
    pub fn link(&mut self, kind: &str, from: &str, to: &str) {
        self.relationships.push(relationship(kind, from, to));
    }

    /// The entity with `id`, to change.
    pub fn entity(&mut self, id: &str) -> Option<&mut Value> {
        self.entities.iter_mut().find(|entity| entity["id"] == id)
    }

    /// The extraction: its entities, its relationships (each once), and its metadata, with its limitations when the
    /// revision has packages.
    pub fn into_extraction(self) -> Value {
        let mut metadata = json!({"source": SOURCE, "effective": true});
        if self.present {
            metadata["limitations"] = json!(self.limitations);
        }
        extraction(SCHEMA, self.entities, unique_relationships(self.relationships), Some(metadata))
    }
}

fn entity(id: &str, kind: &str, label: &str, data: Value) -> Value {
    json!({"id": id, "kind": kind, "label": label, "data": data, "confidence": AUTHORITATIVE})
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
