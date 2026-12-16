//! The core of the `github-agentic-workflows` built-in, public so a team composes its own conventions on top of it
//! rather than fork it: GitHub Agentic Workflows (gh-aw), each markdown workflow under `.github/workflows` read from its
//! front matter as gh-aw reads it (what starts it, the engine, tools and their scope, network allowlist, permissions,
//! safe outputs and their limits, secrets, imports and skills, budgets) and whether its compiled `.lock.yml` is
//! current, as `architecture/v0` in the `agentic-workflows/v0` vocabulary (`docs/models/agentic-workflow-model.md`).
//! The checked-in markdown is the workflow, so reading it runs nothing and needs no trust.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Workflows`]: [`PASS_FILES`] finds the workflow
//! files the inputs select, [`PASS_WORKFLOWS`] reads each one's front matter and what it imports ([`Workflow`],
//! [`Import`]), [`PASS_LOCKS`] checks its compiled lock file ([`Lock`]), [`PASS_CAPABILITIES`] derives what it may do
//! and how it runs ([`Capabilities`], [`Trigger`], [`SafeOutputs`], [`Engine`], [`Budget`]), [`PASS_GROUPS`] puts it in
//! its group, and [`PASS_GRAPH`] draws the workflows, their groups and the workflows each one dispatches. A team's
//! conventions are passes of its own: one after [`PASS_CAPABILITIES`] can add to what each workflow shows
//! ([`Workflow::data`]) or what is said about it ([`Workflow::findings`]). [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_agentic_workflows::{PASS_CAPABILITIES, Pass, defaults, finding};
//!
//! fn main() -> std::process::ExitCode {
//!     // The team's agents never reach the open internet: a workflow allowing any domain is flagged.
//!     let open_network = Pass::new("open-network", |workflows| {
//!         for workflow in &mut workflows.workflows {
//!             if workflow.capabilities.allowed.contains("*") {
//!                 workflow.findings.push(finding("open-network", "It allows any domain.".to_owned()));
//!             }
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_agentic_workflows::main(defaults().after(PASS_CAPABILITIES, [open_network]))
//! }
//! ```

mod capabilities;
mod diagnostics;
mod document;
mod entity;
mod fields;
mod groups;
mod hash;
mod imports;
mod lock;
mod outputs;
mod passes;
mod paths;
mod settings;
mod triggers;
mod workflow;

pub use capabilities::{Capabilities, permissions};
pub use diagnostics::{Diagnostics, diagnostics};
pub use document::{Document, normalize, split};
pub use entity::group_entity;
pub use fields::unrecognized as unrecognized_fields;
pub use fields::{connected as connector_outputs, default_max, known, migrate, release, source as gh_aw_source};
pub use groups::groups as read_groups;
pub use hash::{Hashes, Read, hashes, imports_of};
pub use imports::{Classes, Import, Skill, imports as read_imports, skills as read_skills};
pub use lock::{Lock, LockStatus, finding, lock as check_lock, lock_path};
pub use outputs::{Handler, SafeOutputs, outputs as safe_outputs};
pub use passes::{PASS_CAPABILITIES, PASS_FILES, PASS_GRAPH, PASS_GROUPS, PASS_LOCKS, PASS_WORKFLOWS, Pass, Passes, defaults};
pub use paths::{clean, dir, github_folder, join, resolve_import, runtime_candidates, within};
pub use settings::{Budget, Engine, concurrency, custom, engine, limits, limits_data, secrets};
pub use triggers::{Activation, DEFAULT_ROLES, Trigger, activation, triggers};
pub use workflow::{Kind, Workflow, classify, stem};

use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, extraction, globs, relationship, strings, unique_relationships};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

/// The built-in's extractor ID.
pub const EXTRACTOR: &str = "github-agentic-workflows";
/// The schema every extraction declares.
pub const SCHEMA: &str = "architecture/v0";
/// The vocabulary every extraction declares, defined in `docs/models/agentic-workflow-model.md`.
pub const VOCABULARY: &str = "agentic-workflows/v0";
/// The workflow files read without `inputs.paths`.
pub const DEFAULT_PATHS: &[&str] = &[".github/workflows/*.md"];
/// What every extraction says it doesn't read.
const LIMITATIONS: &[&str] = &[
    "The front matter as declared, merged with local imports: gh-aw's compiler isn't run, so natural-language triggers stay as written and defaults gh-aw fills in are shown only where noted.",
    "Imports from other repositories are listed but not read; gh-aw fetches them when it compiles.",
];

/// What passes share: the revision they read, the workflow files and the classes their imports and skills fall in,
/// each workflow, and the entities, relationships, limitations and metadata they draw.
pub struct Workflows<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The workflow files `inputs.paths` and `inputs.exclude` select, in path order, by [`PASS_FILES`]; README.md
    /// files are left out.
    pub files: Vec<String>,
    /// `inputs.classes`, by [`PASS_FILES`].
    pub classes: Classes,
    /// Each workflow, in path order, by [`PASS_WORKFLOWS`] (files without `on`, shared components, aren't).
    pub workflows: Vec<Workflow>,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`].
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// What the extraction doesn't read.
    pub limitations: Vec<String>,
    /// More metadata of the extraction, beside its engine, gh-aw release, workflow count, compilers and limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Workflows<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Workflows {
            cx,
            files: vec![],
            classes: Classes::default(),
            workflows: vec![],
            entities: vec![],
            relationships: vec![],
            limitations: LIMITATIONS.iter().map(|limitation| (*limitation).to_owned()).collect(),
            metadata: Map::new(),
        }
    }

    /// [`PASS_FILES`]: reads `inputs.classes`, and finds the workflow files `inputs.paths` (default
    /// [`DEFAULT_PATHS`]) and `inputs.exclude` select ([`workflow_files`]).
    pub fn find_files(&mut self) -> Result<()> {
        let inputs = &self.cx.definition()["inputs"];
        self.classes = Classes::read(inputs.get("classes"))?;
        self.files = workflow_files(self.cx, inputs)?;
        Ok(())
    }

    /// [`PASS_WORKFLOWS`]: reads each workflow file ([`Workflow::read`]); a file without `on` isn't a workflow.
    pub fn read_workflows(&mut self) -> Result<()> {
        let cx = self.cx;
        let read = reader(cx);
        self.workflows.clear();
        for path in &self.files {
            let content = cx.read_source(path)?;
            self.workflows.extend(Workflow::read(path, &content, &self.classes, &read));
        }
        Ok(())
    }

    /// [`PASS_LOCKS`]: checks each workflow's compiled lock file ([`Workflow::check_lock`]).
    pub fn check_locks(&mut self) -> Result<()> {
        let read = reader(self.cx);
        for workflow in &mut self.workflows {
            workflow.check_lock(&read);
        }
        Ok(())
    }

    /// [`PASS_CAPABILITIES`]: derives what each workflow may do and how it runs ([`Workflow::describe`]).
    pub fn derive_capabilities(&mut self) -> Result<()> {
        for workflow in &mut self.workflows {
            workflow.describe(&self.classes);
        }
        Ok(())
    }

    /// [`PASS_GROUPS`]: puts each workflow in the group `inputs.groups` gives it ([`read_groups`]).
    pub fn group(&mut self) -> Result<()> {
        let named: Vec<(String, String)> = self
            .workflows
            .iter()
            .map(|workflow| (workflow.path.clone(), workflow.label().to_owned()))
            .collect();
        let grouped = groups::groups(self.cx.definition()["inputs"].get("groups"), &named).context("inputs.groups")?;
        for workflow in &mut self.workflows {
            workflow.group = grouped.get(&workflow.path).cloned();
        }
        Ok(())
    }

    /// [`PASS_GRAPH`]: each workflow's entity, a `group` entity per group containing its workflows, and `dispatches`
    /// from a workflow to the workflows in its directory its safe outputs start.
    pub fn draw(&mut self) -> Result<()> {
        let mut relationships = Vec::new();
        for workflow in &self.workflows {
            let from = format!("workflow:{}", workflow.path);
            let directory = dir(&workflow.path);
            for name in workflow.dispatched() {
                let target = self
                    .workflows
                    .iter()
                    .find(|other| other.label() == name && dir(&other.path) == directory);
                if let Some(target) = target {
                    relationships.push(relationship("dispatches", &from, &format!("workflow:{}", target.path)));
                }
            }
        }
        let mut members: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for workflow in &self.workflows {
            if let Some(group) = &workflow.group {
                relationships.push(relationship(
                    "contains",
                    &format!("group:{group}"),
                    &format!("workflow:{}", workflow.path),
                ));
                members.entry(group).or_default().push(workflow.label());
            }
        }
        self.entities = self.workflows.iter().map(Workflow::entity).collect();
        for (group, names) in members {
            self.entities.push(group_entity(group, names));
        }
        self.relationships = unique_relationships(relationships);
        Ok(())
    }

    /// The extraction: the entities and relationships, and metadata naming gh-aw's release, the workflow count, the
    /// compilers of their locks and the limitations.
    fn extraction(self) -> Value {
        let compilers: BTreeSet<&str> = self
            .workflows
            .iter()
            .filter_map(|workflow| workflow.lock.as_ref()?.compiler.as_deref())
            .collect();
        let mut metadata = self.metadata;
        metadata.insert("engine".into(), json!("gh-aw"));
        metadata.insert("ghAw".into(), fields::source());
        metadata.insert("workflows".into(), json!(self.workflows.len()));
        metadata.insert("compilers".into(), json!(compilers));
        metadata.insert("limitations".into(), json!(self.limitations));
        let mut extraction = extraction(SCHEMA, self.entities, self.relationships, Some(Value::Object(metadata)));
        extraction["vocabularies"] = json!([VOCABULARY]);
        extraction
    }
}

/// Reads a project-relative file of `cx`'s revision, or `None` when it doesn't have it, it is a directory or the path
/// climbs out of the project: how workflows, imports and lock files are read.
pub fn reader(cx: &Context) -> impl Fn(&str) -> Option<String> + '_ {
    move |path: &str| {
        if path.starts_with("..") || !cx.exists(path).ok()? || cx.is_dir(path).ok()? {
            return None;
        }
        cx.read_source(path).ok()
    }
}

/// The workflow files `inputs` select, in path order: `paths` (default [`DEFAULT_PATHS`]) without `exclude`, README.md
/// files left out. Its globs are the anchors of the extraction's subject: one that selects none of them is missing, and
/// with every one missing (before the first workflow was added) the workflows are absent.
pub fn workflow_files(cx: &Context, inputs: &Value) -> Result<Vec<String>> {
    let patterns = match inputs.get("paths").filter(|paths| !paths.is_null()) {
        Some(paths) => strings(paths, "inputs.paths")?,
        None => DEFAULT_PATHS.iter().map(|pattern| (*pattern).to_owned()).collect(),
    };
    anyhow::ensure!(!patterns.is_empty(), "inputs.paths must name at least one glob");
    let exclude = globs(inputs.get("exclude").filter(|exclude| !exclude.is_null()), "inputs.exclude")?;
    let candidates: Vec<String> = cx
        .files()?
        .iter()
        .filter(|file| file.ends_with(".md") && !stem(file).eq_ignore_ascii_case("readme"))
        .filter(|file| !exclude.iter().any(|glob| glob.is_match(file)))
        .cloned()
        .collect();
    for pattern in &patterns {
        cx.subject_matches(pattern, &candidates)?;
    }
    let paths = globs(Some(&json!(patterns)), "inputs.paths")?;
    Ok(candidates
        .into_iter()
        .filter(|file| paths.iter().any(|glob| glob.is_match(file)))
        .collect())
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut workflows = Workflows::new(cx);
    for pass in &passes.0 {
        pass.run(&mut workflows)?;
    }
    Ok(workflows.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
