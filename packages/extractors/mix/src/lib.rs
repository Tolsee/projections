//! The core of the `mix-dependencies` built-in, public so a team composes its own package conventions on top of it
//! rather than fork it: the packages a Mix project locks, from `mix.lock` with the dependencies each `mix.exs` declares
//! (an umbrella's applications too), read from the revision's files with no Elixir, no Mix and no network.
//!
//! The built-in is [`defaults`], a composition of named passes over a [`Database`]: [`PASS_PROJECTS`] reads the root's
//! `mix.exs` and an umbrella's applications into [`Project`]s, [`PASS_LOCKFILE`] reads `mix.lock` into [`Locked`]
//! packages, and [`PASS_GRAPH`] draws the projects, the packages and what depends on what. A team's conventions are
//! passes of its own: one before [`PASS_GRAPH`] can change what was read; one after it can annotate what was drawn,
//! with [`Database::project`] and [`Database::locked`] saying which project or locked package each entity is drawn
//! from. [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_mix::{PASS_GRAPH, Pass, defaults};
//! use serde_json::json;
//!
//! fn main() -> std::process::ExitCode {
//!     // Packages from the company's own Hex organization are its own.
//!     let internal = Pass::new("internal-packages", |database| {
//!         let internal: Vec<String> = database
//!             .entities
//!             .iter()
//!             .filter_map(|entity| entity["id"].as_str())
//!             .filter(|id| database.locked(id).is_some_and(|package| package.source.as_deref() == Some("hexpm:acme")))
//!             .map(str::to_owned)
//!             .collect();
//!         for entity in &mut database.entities {
//!             if entity["id"].as_str().is_some_and(|id| internal.iter().any(|known| known == id)) {
//!                 entity["data"]["internal"] = json!(true);
//!             }
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_mix::main(defaults().after(PASS_GRAPH, [internal]))
//! }
//! ```

mod entities;
mod graph;
mod passes;
mod read;
mod term;

pub use entities::local;
pub use graph::{Graph, graph};
pub use passes::{PASS_GRAPH, PASS_LOCKFILE, PASS_PROJECTS, Pass, Passes, defaults};
pub use read::{Dependency, Locked, Manifest, dependency, lockfile as parse_lockfile, manifest as parse_manifest};
pub use term::Term;

use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, extraction, input, key, repository_path};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "mix-dependencies";

/// The root project's entity ID.
pub const ROOT: &str = "project-root";

/// A Mix project: the root, or an umbrella application.
#[derive(Clone, Debug)]
pub struct Project {
    /// Its entity ID: [`ROOT`], or `project:<app>` for an umbrella application.
    pub id: String,
    /// Its `app`, else its directory's name.
    pub label: String,
    /// Its directory relative to the root (`.` for the root).
    pub directory: String,
    /// Its `mix.exs`, when the revision has one.
    pub manifest: Option<String>,
    /// Its `version`, when a string.
    pub version: Option<String>,
    /// `None` when its `deps` are built by code that reading can't follow.
    pub dependencies: Option<Vec<Dependency>>,
    /// The keyword list its `mix.exs`'s `project/0` returns, for what a team records there beyond Mix's own keys.
    pub definition: Option<Term>,
}

/// What passes share: the revision they read, its projects and lockfile, and the entities, relationships and metadata
/// they draw.
pub struct Database<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// Whether the revision has the project (its `mix.exs`, else its `mix.lock`), by [`PASS_PROJECTS`]: a revision
    /// without it has no packages, and its extraction is absent.
    pub present: bool,
    /// The project's directory, `inputs.root`, relative to the repository: empty for its root.
    pub root: String,
    /// The projects, the root first, by [`PASS_PROJECTS`].
    pub projects: Vec<Project>,
    /// `mix.lock`'s path, beside the root's `mix.exs`.
    pub lock_path: String,
    /// The locked packages, by [`PASS_LOCKFILE`]; none when the revision has no `mix.lock`.
    pub lockfile: Option<Vec<Locked>>,
    /// Each locked package's entity ID, with its index into [`Database::lockfile`], by [`PASS_GRAPH`].
    pub packages: BTreeMap<String, usize>,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`]. [`extract`] sorts both by ID.
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// The extraction's metadata, by [`PASS_GRAPH`].
    pub metadata: Map<String, Value>,
}

impl<'c> Database<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Database {
            cx,
            present: false,
            root: String::new(),
            projects: vec![],
            lock_path: String::new(),
            lockfile: None,
            packages: BTreeMap::new(),
            entities: vec![],
            relationships: vec![],
            metadata: Map::new(),
        }
    }

    /// `name` in the project's directory.
    fn join(&self, name: &str) -> String {
        if self.root.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.root)
        }
    }

    /// The projects pass: the root's `mix.exs` in `inputs.root`, and an umbrella's applications, each
    /// `<apps_path>/<name>/mix.exs`.
    pub fn read_projects(&mut self) -> Result<()> {
        let cx = self.cx;
        self.root = repository_path(input(cx.definition(), "root", Some("."))?)?;
        let (manifest_path, lock_path) = (self.join("mix.exs"), self.join("mix.lock"));
        self.lock_path = lock_path.clone();
        let files: BTreeSet<&str> = cx.files()?.iter().map(String::as_str).collect();
        // The subject is the project: its mix.exs, else its mix.lock. A revision with neither (before the project was
        // added) has no packages, and a lockfile's absence beside the manifest isn't a missing subject.
        let anchor = if files.contains(manifest_path.as_str()) || !files.contains(lock_path.as_str()) {
            &manifest_path
        } else {
            &lock_path
        };
        if !cx.subject_exists(anchor)? {
            return Ok(());
        }
        self.present = true;
        let read_manifest = |path: &str| -> Result<Option<Manifest>> {
            Ok(if files.contains(path) {
                Some(read::manifest(&cx.read_source(path)?))
            } else {
                None
            })
        };
        let manifest = read_manifest(&manifest_path)?;
        let directory = if self.root.is_empty() { "." } else { self.root.as_str() };
        self.projects = vec![Project {
            id: ROOT.to_owned(),
            label: manifest.as_ref().and_then(|m| m.app.clone()).unwrap_or_else(|| {
                directory
                    .rsplit('/')
                    .next()
                    .filter(|name| *name != ".")
                    .unwrap_or("(project root)")
                    .to_owned()
            }),
            directory: ".".to_owned(),
            manifest: manifest.as_ref().map(|_| manifest_path.clone()),
            version: manifest.as_ref().and_then(|m| m.version.clone()),
            dependencies: manifest.as_ref().map_or(Some(vec![]), |m| m.dependencies.clone()),
            definition: manifest.as_ref().and_then(|m| m.project.clone()),
        }];
        if let Some(apps) = manifest.as_ref().and_then(|m| m.apps_path.as_deref()) {
            let prefix = self.join(apps.trim_end_matches('/'));
            let mut applications: Vec<&str> = files
                .iter()
                .filter_map(|file| file.strip_prefix(&format!("{prefix}/"))?.strip_suffix("/mix.exs"))
                .filter(|name| !name.contains('/'))
                .collect();
            applications.sort();
            for name in applications {
                let path = format!("{prefix}/{name}/mix.exs");
                let app = read_manifest(&path)?.unwrap_or_default();
                let label = app.app.clone().unwrap_or_else(|| name.to_owned());
                self.projects.push(Project {
                    id: key(&["project", &label]),
                    label,
                    directory: format!("{}/{name}", apps.trim_end_matches('/')),
                    manifest: Some(path),
                    version: app.version,
                    dependencies: app.dependencies,
                    definition: app.project,
                });
            }
        }
        Ok(())
    }

    /// The lockfile pass: `mix.lock`, when the revision has it. One Mix can't have written fails, naming it.
    pub fn read_lockfile(&mut self) -> Result<()> {
        if !self.present {
            return Ok(());
        }
        let path = &self.lock_path;
        if self.cx.input_exists(path)? {
            self.lockfile = Some(read::lockfile(&self.cx.read_source(path)?).with_context(|| format!("Cannot read {path}"))?);
        }
        Ok(())
    }

    /// The graph pass: [`graph`] of the projects and the lockfile.
    pub fn draw(&mut self) -> Result<()> {
        if !self.present {
            return Ok(());
        }
        let graph = graph(&self.projects, self.lockfile.as_deref(), &self.lock_path);
        self.entities.extend(graph.entities);
        self.relationships.extend(graph.relationships);
        self.metadata.extend(graph.metadata);
        self.packages.extend(graph.packages);
        Ok(())
    }

    /// The project an entity ([`ROOT`], `project:web`) is drawn from.
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// The locked package a package's entity (`package:jason`) is drawn from; none for a project, or a package the
    /// lockfile doesn't lock.
    pub fn locked(&self, id: &str) -> Option<&Locked> {
        self.lockfile.as_ref()?.get(*self.packages.get(id)?)
    }
}

/// The object `value` is, or an empty one.
pub(crate) fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`]. Its entities and
/// relationships are sorted by ID.
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut database = Database::new(cx);
    for pass in &passes.0 {
        pass.run(&mut database)?;
    }
    database.entities.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    database.relationships.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let metadata = (!database.metadata.is_empty()).then_some(Value::Object(database.metadata));
    Ok(extraction("graph/v0", database.entities, database.relationships, metadata))
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
