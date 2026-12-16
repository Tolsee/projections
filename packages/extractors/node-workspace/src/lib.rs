//! The core of the `workspace-dependencies` built-in, public so a team composes its own conventions on top of it
//! rather than fork it: a Node workspace's package graph with declared ranges and lockfile resolutions, read the way
//! npm, pnpm, Yarn and Bun read them.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Dependencies`]: [`PASS_WORKSPACE`] reads the
//! root manifest, finds the package manager and the workspace's packages, [`PASS_LOCKFILE`] parses the lockfile, and
//! [`PASS_GRAPH`] draws the packages, what each declares and what the lockfile installs. A team's conventions are
//! passes of its own after it: [`Dependencies::package`] is the workspace package an entity is drawn from, its
//! manifest included. [`main`] runs a composition as an extractor.

mod declarations;
mod installed;
mod lockfile;
mod manager;
mod passes;
mod patterns;
mod registries;
mod source;
mod workspace;

pub use manager::Manager;
pub use passes::{PASS_GRAPH, PASS_LOCKFILE, PASS_WORKSPACE, Pass, Passes, defaults};
pub use workspace::{Package, Workspace};

use anyhow::{Context as _, Result};
use lockfile::Lockfile;
use projections_extractor_sdk::{Context, extraction, input, repository_path, without_bom};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "workspace-dependencies";

/// The extraction schema.
const SCHEMA: &str = "graph/v0";

/// External packages, relationships and unresolved dependencies, as the graph
/// is assembled.
#[derive(Default)]
struct Graph {
    external: BTreeMap<String, Value>,
    relationships: Vec<Value>,
    unresolved: Vec<Value>,
}

/// What the passes read and build: the workspace, its lockfile, then the graph.
pub struct Dependencies<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The workspace root's directory with a trailing `/`, or empty for the repository root (`inputs.root`), by
    /// [`PASS_WORKSPACE`].
    pub base: String,
    /// Whether the revision lacks the workspace's `package.json` (before it was added): later passes do nothing, and
    /// the extraction is absent.
    pub absent: bool,
    /// The package manager, by [`PASS_WORKSPACE`].
    pub manager: Option<Manager>,
    /// The workspace's packages, the root first, by [`PASS_WORKSPACE`].
    pub workspace: Option<Workspace>,
    /// The lockfiles present and the one the package manager reads, its packages and the workspace patterns it
    /// selects, by [`PASS_WORKSPACE`] and [`PASS_LOCKFILE`].
    pub(crate) lockfiles: Vec<&'static str>,
    pub(crate) lockfile_name: Option<&'static str>,
    pub(crate) selection: Option<patterns::Selection>,
    pub(crate) lockfile: Option<Lockfile>,
    /// The packages, external ones included, and the dependencies between them, by [`PASS_GRAPH`].
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// The extraction's metadata (the package manager, lockfile, unresolved dependencies and limitations), by
    /// [`PASS_GRAPH`].
    pub metadata: Map<String, Value>,
}

impl<'c> Dependencies<'c> {
    /// Nothing read yet, for `cx`.
    pub fn new(cx: &'c Context) -> Self {
        Dependencies {
            cx,
            base: String::new(),
            absent: false,
            manager: None,
            workspace: None,
            lockfiles: Vec::new(),
            lockfile_name: None,
            selection: None,
            lockfile: None,
            entities: Vec::new(),
            relationships: Vec::new(),
            metadata: Map::new(),
        }
    }

    /// A file of the workspace root, by name, as its package manager reads it (a byte order mark ignored); `None` when
    /// the revision doesn't have it.
    fn read_text(&self, name: &str) -> Result<Option<String>> {
        let file = format!("{}{name}", self.base);
        if self.cx.files()?.contains(&file) {
            Ok(Some(without_bom(&self.cx.read_source(&file)?).to_owned()))
        } else {
            Ok(None)
        }
    }

    /// [`PASS_WORKSPACE`]: reads `inputs.root` and the root `package.json`, finds the package manager
    /// ([`Manager`]) and the lockfile it reads, and reads the workspace's packages as it selects them.
    pub fn read_workspace(&mut self) -> Result<()> {
        let cx = self.cx;
        let (files, definition) = (cx.files()?, cx.definition());
        let requested = input(definition, "root", Some("."))?;
        let prefix = repository_path(requested)?;
        self.base = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
        let present: BTreeSet<&str> = files.iter().map(String::as_str).collect();
        let root_file = format!("{}package.json", self.base);
        // A revision without the workspace (before it was added) has no packages.
        if !cx.subject_exists(&root_file)? {
            self.absent = true;
            return Ok(());
        }
        let root = Package::read(cx, String::new(), root_file)?;
        let lockfiles: Vec<&'static str> = manager::LOCKFILES
            .into_iter()
            .filter(|name| present.contains(format!("{}{name}", self.base).as_str()))
            .collect();
        let read_text = |name: &str| self.read_text(name);
        let manager = manager::detect(definition, &root.manifest, &lockfiles, &read_text)?;
        let lockfile_name = manager.lockfile(&lockfiles);
        let selection = workspace::selection(manager, &root.manifest, &read_text)?;
        let workspace = Workspace::read(cx, files, &self.base, manager, &selection, root)?;
        self.lockfiles = lockfiles;
        self.lockfile_name = lockfile_name;
        self.workspace = Some(workspace);
        self.manager = Some(manager);
        self.selection = Some(selection);
        Ok(())
    }

    /// [`PASS_LOCKFILE`]: parses the lockfile the package manager reads, with the registries its configuration names.
    pub fn read_lockfile(&mut self) -> Result<()> {
        let (Some(manager), Some(name)) = (self.manager, self.lockfile_name) else {
            return Ok(());
        };
        let read_text = |name: &str| self.read_text(name);
        let registries = registries::Registries::read(manager, &read_text)?;
        let text = read_text(name)?.context("lockfile disappeared")?;
        self.lockfile = Some(Lockfile::parse(manager, name, &text, &registries)?);
        Ok(())
    }

    /// [`PASS_GRAPH`]: draws each workspace package, what each declares as the lockfile resolves it, and what the
    /// lockfile installs for them in turn, transitively.
    pub fn draw(&mut self) -> Result<()> {
        let (Some(manager), Some(workspace)) = (self.manager, self.workspace.as_ref()) else {
            return Ok(());
        };
        let lockfile = self.lockfile.as_ref();
        let lockfile_path = self.lockfile_name.map(|n| format!("{}{n}", self.base));
        let mut entities = workspace.entities();
        let mut graph = Graph::default();
        let declarations = declarations::declare(workspace, manager, lockfile, &mut graph.unresolved)?;
        let installed: &[lockfile::Installed] = lockfile.map_or(&[], |l| &l.packages);
        let reached = installed::reached(installed, &declarations);
        let installed_ids = installed::identities(installed, &reached, &declarations::installed_targets(&declarations));
        declarations::relate(declarations, workspace, &installed_ids, &mut graph);
        installed::Transitive {
            installed,
            reached: &reached,
            ids: &installed_ids,
            workspace,
            lockfile_path: lockfile_path.as_deref(),
        }
        .relate(&mut graph)?;

        entities.extend(graph.external.into_values());
        let mut relationships = graph.relationships;
        relationships.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        let mut metadata = json!({
            "packageManager":manager.name(),
            "lockfile":lockfile_path,
            "unresolved":graph.unresolved,
        });
        if let Some(lockfile) = lockfile {
            metadata["lockfileVersion"] = json!(lockfile.version);
        }
        let mut limitations: Vec<String> = Vec::new();
        if let Some(selection) = &self.selection
            && !selection.ignored.is_empty()
        {
            metadata["ignoredPatterns"] = json!(selection.ignored);
            limitations.push("Yarn classic ignores negated workspace patterns, so the packages they name remain workspaces.".to_owned());
        }
        if manager == Manager::Bun && lockfile.is_none() && self.lockfiles.contains(&manager::BUN_BINARY) {
            limitations.push(
                "bun.lockb is Bun's binary lockfile, which isn't read, so dependencies show their declared ranges without resolved versions. Bun 1.2 and newer write the text lockfile bun.lock: run `bun install --save-text-lockfile` once to switch.".to_owned(),
            );
        }
        limitations.extend(workspace.duplicate_names());
        if !limitations.is_empty() {
            metadata["limitations"] = json!(limitations);
        }
        self.entities = entities;
        self.relationships = relationships;
        self.metadata = metadata.as_object().cloned().unwrap_or_default();
        Ok(())
    }

    /// The workspace package entity `id` is drawn from, with its manifest (`Package::manifest`), by [`PASS_GRAPH`];
    /// `None` for an installed package.
    pub fn package(&self, id: &str) -> Option<&Package> {
        let workspace = self.workspace.as_ref()?;
        workspace.packages.get(*workspace.by_id.get(id)?)
    }

    /// The extraction: absent for a revision without the workspace, else the graph.
    pub fn extraction(self) -> Value {
        if self.absent {
            return extraction(SCHEMA, vec![], vec![], None);
        }
        extraction(SCHEMA, self.entities, self.relationships, Some(Value::Object(self.metadata)))
    }
}

/// The extraction `passes` build from the revision `cx` examines.
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut dependencies = Dependencies::new(cx);
    for pass in &passes.0 {
        pass.run(&mut dependencies)?;
    }
    Ok(dependencies.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}

/// Why the lockfile `definition` reads can't be read because of its version
/// (a newer `bun.lock` than this extractor reads, say), as extracting would fail
/// with it, for `projections doctor` and `projections explore` to say before it
/// runs. `read` reads a file relative to the project, `None` when it is absent.
/// `None` when the lockfile is read, or the workspace fails for another reason
/// (extracting says why).
pub fn unsupported_lockfile(definition: &Value, read: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let requested = definition["inputs"]["root"].as_str().unwrap_or(".");
    let prefix = repository_path(requested).ok()?;
    let base = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
    let manifest = projections_extractor_sdk::parse_json(without_bom(&read(&format!("{base}package.json"))?)).ok()?;
    let texts: BTreeMap<&str, String> = manager::LOCKFILES
        .into_iter()
        .filter_map(|name| Some((name, read(&format!("{base}{name}"))?)))
        .collect();
    let lockfiles: Vec<&str> = texts.keys().copied().collect();
    let read_text = |name: &str| -> Result<Option<String>> {
        Ok(match texts.get(name) {
            Some(text) => Some(text.clone()),
            None => read(&format!("{base}{name}")),
        })
    };
    let manager = manager::detect(definition, &manifest, &lockfiles, &read_text).ok()?;
    let name = manager.lockfile(&lockfiles)?;
    let problem = Lockfile::unsupported_version(manager, without_bom(&texts[name]))?;
    Some(format!("Cannot read {base}{name}: {problem}"))
}
