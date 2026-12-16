//! The core of the `nuget-dependencies` built-in, public so a team composes its own dependency conventions on top of it
//! rather than fork it: the resolved NuGet package graph of a revision's .NET projects, direct and transitive, from the
//! `project.assets.json` each restore writes. It imports the assets files the definition names, or restores each
//! project with the repository's own `dotnet` (with trust) into a private folder.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Dependencies`]: [`PASS_ASSETS`] reads each
//! project's assets ([`import`] or [`restore`]), [`PASS_GRAPH`] draws the projects, their target frameworks and what
//! each resolves, from the assets' typed facts ([`Project::name`], [`Project::targets`]), and [`PASS_LIMITATIONS`]
//! says how they were read and which projects were skipped. A team's conventions are passes of its own: one before
//! [`PASS_GRAPH`] can leave projects out (its test or sample projects, say); one after it can draw what its
//! conventions mean (which team owns a package, a feed of its own) with IDs of its own. [`main`] runs a composition as
//! an extractor.
//!
//! ```no_run
//! use projections_extractor_nuget::{PASS_GRAPH, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // The repository's test projects aren't part of what it ships.
//!     let shipped = Pass::new("shipped", |dependencies| {
//!         dependencies
//!             .projects
//!             .retain(|project| !project.name().is_ok_and(|name| name.ends_with(".Tests")));
//!         Ok(())
//!     });
//!     projections_extractor_nuget::main(defaults().before(PASS_GRAPH, [shipped]))
//! }
//! ```

mod assets;
mod constants;
mod graph;
mod passes;
mod paths;
mod restore;

pub use assets::{Library, Project, Target};
pub use constants::{
    AUTHORITATIVE, DEPENDS_ON, DIRECT_DEPENDENCY, EXTRACTOR, IMPORTED, LIBRARY_PREFIX, PACKAGE, PASS_ASSETS, PASS_GRAPH, PASS_LIMITATIONS,
    PROJECT, PROJECT_PREFIX, PROJECT_REFERENCE, REFERENCES_PROJECT, RESOLVED, RESTORED, SCHEMA, SOURCE, TARGET_FRAMEWORK, TARGET_PREFIX,
    TARGETS,
};
pub use graph::{library_id, project_id, target_id};
pub use passes::{Pass, Passes, defaults};
pub use restore::{Restored, import, restore};

use anyhow::Result;
use projections_extractor_sdk::{Context, extraction, unique_relationships};
use serde_json::{Value, json};
use std::process::ExitCode;

/// Whether a definition with `inputs` requires `--trust`: importing assets reads files; restoring runs the
/// repository's NuGet configuration and MSBuild.
pub fn requires_trust(inputs: &Value) -> bool {
    inputs.get("assetsPaths").is_none()
}

/// What passes share: the revision they read, each project's assets, and the entities, relationships and limitations
/// they draw.
pub struct Dependencies<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// Whether the assets were restored for the revision rather than imported, by [`PASS_ASSETS`].
    pub restored: bool,
    /// Each project's assets, by [`PASS_ASSETS`]. A pass before [`PASS_GRAPH`] can leave projects out, or add some.
    pub projects: Vec<Project>,
    /// The limitations naming the projects a restore skipped, with why, by [`PASS_ASSETS`].
    pub skipped: Vec<String>,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`]. A relationship drawn twice is kept once.
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// `metadata.limitations`, by [`PASS_LIMITATIONS`].
    pub limitations: Vec<String>,
}

impl<'c> Dependencies<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Dependencies {
            cx,
            restored: false,
            projects: vec![],
            skipped: vec![],
            entities: vec![],
            relationships: vec![],
            limitations: vec![],
        }
    }

    /// The assets pass: the assets files `inputs.assetsPaths` names ([`import`]), or each project restored
    /// ([`restore`], with trust), and the projects the restore skipped.
    pub fn read_assets(&mut self) -> Result<()> {
        self.restored = requires_trust(&self.cx.definition()["inputs"]);
        if self.restored {
            let Restored { projects, skipped } = restore(self.cx)?;
            (self.projects, self.skipped) = (projects, skipped);
        } else {
            self.projects = import(self.cx)?;
        }
        Ok(())
    }

    /// The limitations pass: how the assets were read ([`RESTORED`] or [`IMPORTED`]), then each project the restore
    /// skipped, with why.
    pub fn limit(&mut self) {
        self.limitations.push(if self.restored { RESTORED } else { IMPORTED }.to_owned());
        self.limitations.extend(self.skipped.iter().cloned());
    }

    /// Adds an entity of `kind` as the built-in draws them, with what the restore resolved's confidence. An
    /// extension's entities use an ID prefix of its own, never the built-in's.
    pub fn add_entity(&mut self, id: &str, kind: &str, label: &str, data: Value) {
        self.entities.push(graph::entity(id, kind, label, data));
    }

    /// Adds a relationship of `kind` from `from` to `to`, as the built-in draws them.
    pub fn link(&mut self, kind: &str, from: &str, to: &str) {
        self.relationships.push(projections_extractor_sdk::relationship(kind, from, to));
    }

    /// The entity with `id`, to change.
    pub fn entity(&mut self, id: &str) -> Option<&mut Value> {
        self.entities.iter_mut().find(|entity| entity["id"] == id)
    }

    /// The extraction: its entities, its relationships (each once), and its metadata.
    pub fn into_extraction(self) -> Value {
        extraction(
            SCHEMA,
            self.entities,
            unique_relationships(self.relationships),
            Some(json!({"source": SOURCE, "effective": true, "limitations": self.limitations})),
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
