//! The core of the `xcode-modules` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: Xcode projects' modules as `graph/v0`, each target of every `.xcodeproj` with its `PRODUCT_MODULE_NAME`, the
//! targets it depends on and links, the Swift package products it uses with the versions `Package.resolved` pins, and
//! the modules its Swift sources import. Everything is read from the project files and sources; nothing runs.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Xcode`]: [`PASS_PROJECTS`] reads the inputs and
//! each `.xcodeproj` ([`Project`]), [`PASS_TARGETS`] finds each target with its module, dependencies and imports
//! ([`Target`]), [`PASS_PINS`] reads and merges each project's `Package.resolved` ([`Pin`], [`Conflicts`]),
//! [`PASS_GRAPH`] draws the targets and packages ([`Graph`]), and [`PASS_LIMITATIONS`] says what the extraction couldn't
//! read, such as local packages outside the repository ([`local_references_outside`]). A team's conventions are passes
//! of its own: one after [`PASS_TARGETS`] can leave targets out or add to what each one's entity shows
//! ([`Target::data`]). [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_xcode_project::{PASS_TARGETS, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // Test bundles aren't drawn: the team's reviews are about what ships.
//!     let without_tests = Pass::new("without-tests", |xcode| {
//!         xcode
//!             .targets
//!             .retain(|target| !matches!(target.kind.as_str(), "bundle.unit-test" | "bundle.ui-testing"));
//!         Ok(())
//!     });
//!     projections_extractor_xcode_project::main(defaults().after(PASS_TARGETS, [without_tests]))
//! }
//! ```

mod graph;
mod locals;
mod packages;
mod passes;
mod pins;
mod plist;
mod project;
mod settings;
mod sources;
mod targets;

pub use graph::{Graph, build as build_graph};
pub use packages::{Package, ProductDependency, local_folder, local_references, local_references_outside};
pub use passes::{PASS_GRAPH, PASS_LIMITATIONS, PASS_PINS, PASS_PROJECTS, PASS_TARGETS, Pass, Passes, defaults};
pub use pins::{Conflicts, merge as merge_pins, pins as read_pins};
pub use plist::parse as parse_plist;
pub use project::{Project, normalize, product_type};
pub use projections_extractor_swift_support::{Import, Pin};
pub use settings::{Settings, configuration, expand, settings as build_settings};
pub use sources::swift_files;
pub use targets::{Options, Target, id as target_id, targets as read_targets};

use anyhow::{Context as _, Result, ensure};
use projections_extractor_sdk::{Context, extraction, input, strings};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::process::ExitCode;

/// The built-in's extractor ID.
pub const EXTRACTOR: &str = "xcode-modules";

/// The limitation of reading imports from text, whenever imports are read.
const IMPORTS_FROM_TEXT: &str = "Imports are read from the Swift sources' text: imports inside `#if` count whichever branch they're in (marked `conditional`), and `canImport` isn't evaluated.";

/// What passes share: the revision they read, the projects and their targets and pins, and the graph, limitations and
/// metadata they draw.
pub struct Xcode<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// How targets are read, from `inputs.configuration` and `inputs.imports`, by [`PASS_PROJECTS`].
    pub options: Options,
    /// Each `.xcodeproj` read, by [`PASS_PROJECTS`]: those `inputs.projects` names that the revision has, else every
    /// one in it.
    pub projects: Vec<Project>,
    /// Every target of the projects, in their order, by [`PASS_TARGETS`].
    pub targets: Vec<Target>,
    /// Each project's `Package.resolved` path, if it has one, in the projects' order, by [`PASS_PINS`].
    pub resolved: Vec<Option<String>>,
    /// One pin per package the projects pin (the first project's), by [`PASS_PINS`].
    pub pins: Vec<Pin>,
    /// What each project pins of each package the projects pin differently, by [`PASS_PINS`].
    pub conflicts: Conflicts,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`].
    pub graph: Graph,
    /// What the extraction couldn't read, by [`PASS_LIMITATIONS`].
    pub limitations: Vec<String>,
    /// More metadata of the extraction, beside its projects, unresolved modules and products, sources and limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Xcode<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Xcode {
            cx,
            options: Options {
                configuration: None,
                imports: true,
            },
            projects: vec![],
            targets: vec![],
            resolved: vec![],
            pins: vec![],
            conflicts: Conflicts::new(),
            graph: Graph::default(),
            limitations: vec![],
            metadata: Map::new(),
        }
    }

    /// [`PASS_PROJECTS`]: reads `inputs.imports` and `inputs.configuration`, and each `.xcodeproj` `inputs.projects`
    /// names that the revision has, else every one in it. A revision without any (before the app was added) is absent.
    pub fn read_projects(&mut self) -> Result<()> {
        let cx = self.cx;
        let definition = cx.definition();
        let inputs = &definition["inputs"];
        let imports = match inputs.get("imports") {
            None => true,
            Some(value) => value.as_bool().context("`inputs.imports` must be a boolean")?,
        };
        let configuration = inputs
            .get("configuration")
            .map(|_| input(definition, "configuration", None).map(str::to_owned))
            .transpose()?;
        self.options = Options { configuration, imports };
        self.projects.clear();
        for path in project_paths(cx, inputs)? {
            let file = join(&path, "project.pbxproj");
            self.projects.push(Project::read(&path, &cx.read_source(&file)?)?);
        }
        Ok(())
    }

    /// [`PASS_TARGETS`]: every target of the projects, with its module, the targets it depends on and links, the
    /// package products it uses and, with `options.imports`, what its Swift sources import.
    pub fn find_targets(&mut self) -> Result<()> {
        self.targets = targets::targets(self.cx, &self.projects, &self.options)?;
        Ok(())
    }

    /// [`PASS_PINS`]: each project's `Package.resolved`, merged: one pin per package, and what each project pins of a
    /// package they pin differently.
    pub fn read_pins(&mut self) -> Result<()> {
        let cx = self.cx;
        let mut per_project = Vec::new();
        self.resolved.clear();
        for project in &self.projects {
            let resolved = pins::pins(cx, project, cx.files()?)?;
            self.resolved.push(resolved.as_ref().map(|(path, _)| path.clone()));
            per_project.push((project.path.clone(), resolved.map(|(_, pins)| pins).unwrap_or_default()));
        }
        (self.pins, self.conflicts) = pins::merge(per_project);
        Ok(())
    }

    /// [`PASS_GRAPH`]: each target and package and what each target depends on, links and imports. A package the
    /// projects pin differently shows each project's pin (`resolved`) in place of one version.
    pub fn draw(&mut self) -> Result<()> {
        let paths: Vec<String> = self.projects.iter().map(|project| project.path.clone()).collect();
        self.graph = graph::build(&self.targets, &self.pins, &paths, self.options.imports);
        for entity in &mut self.graph.entities {
            let identity = entity["label"].as_str().unwrap_or_default().to_owned();
            if entity["kind"] == "external-package"
                && let Some(by_project) = self.conflicts.get(&identity)
                && let Some(data) = entity["data"].as_object_mut()
            {
                for field in ["version", "revision", "branch"] {
                    data.remove(field);
                }
                data.insert("resolved".into(), json!(by_project));
            }
        }
        Ok(())
    }

    /// [`PASS_LIMITATIONS`]: that imports are read from text, the listed sources the revision lacks, and each project
    /// with local package references outside the repository ([`local_references_outside`]).
    pub fn note_limitations(&mut self) -> Result<()> {
        if self.options.imports {
            self.limitations.push(IMPORTS_FROM_TEXT.to_owned());
            let missing = self.missing_sources().len();
            if missing > 0 {
                self.limitations.push(missing_sources_limitation(missing));
            }
        }
        for project in &self.projects {
            if !local_references_outside(self.cx, project).is_empty() {
                self.limitations.push(format!(
                    "{} has local Swift package references outside the repository that were not read.",
                    project.path
                ));
            }
        }
        Ok(())
    }

    /// The sources the projects list that the revision doesn't have, each once, in order.
    pub fn missing_sources(&self) -> BTreeSet<&str> {
        self.targets.iter().flat_map(|target| &target.missing).map(String::as_str).collect()
    }

    /// The extraction: the graph, and metadata naming the projects, what wasn't resolved or read, and the limitations.
    fn extraction(mut self) -> Value {
        let unnamed: Vec<&str> = self
            .targets
            .iter()
            .filter(|target| target.module.is_none())
            .map(|target| target.id.as_str())
            .collect();
        let unread: Vec<&Value> = self.targets.iter().flat_map(|target| &target.unread).collect();
        let described: Vec<Value> = self
            .projects
            .iter()
            .enumerate()
            .map(|(index, project)| {
                let resolved = self.resolved.get(index).cloned().flatten();
                json!({"path": project.path, "objectVersion": project.object_version, "resolved": resolved})
            })
            .collect();
        let mut metadata = std::mem::take(&mut self.metadata);
        for (field, value) in [
            ("projects", json!(described)),
            ("unresolvedModules", json!(unnamed)),
            ("unresolved", json!(self.graph.unresolved)),
            ("unreadSources", json!(unread)),
            ("missingSources", json!(self.missing_sources())),
        ] {
            metadata.insert(field.into(), value);
        }
        if !self.limitations.is_empty() {
            metadata.insert("limitations".into(), json!(self.limitations));
        }
        extraction(
            "graph/v0",
            self.graph.entities,
            self.graph.relationships,
            Some(Value::Object(metadata)),
        )
    }
}

/// The limitation of `count` listed sources the revision lacks.
fn missing_sources_limitation(count: usize) -> String {
    let (plural, are, their, them) = if count == 1 {
        ("", "isn't", "its", "it")
    } else {
        ("s", "aren't", "their", "them")
    };
    format!(
        "{count} Swift source{plural} the projects list {are} in the revision (generated at build time, or ignored by Git), so {their} imports aren't read; `missingSources` lists {them}."
    )
}

/// The `.xcodeproj` directories to read: those `inputs.projects` names that the revision has, else every one in it.
fn project_paths(cx: &Context, inputs: &Value) -> Result<Vec<String>> {
    if let Some(declared) = inputs.get("projects") {
        let mut found = Vec::new();
        let declared = strings(declared, "inputs.projects")?;
        ensure!(
            !declared.is_empty(),
            "`inputs.projects` must name at least one .xcodeproj directory"
        );
        for path in declared {
            let path = path.trim_end_matches('/').to_owned();
            ensure!(
                path.ends_with(".xcodeproj"),
                "`inputs.projects` names .xcodeproj directories, not {path}"
            );
            if cx.subject_exists(&join(&path, "project.pbxproj"))? {
                found.push(path);
            }
        }
        return Ok(found);
    }
    let files = cx.files()?;
    // A revision without any (before the app was added) has no modules.
    cx.subject_matches("**/*.xcodeproj/project.pbxproj", files)?;
    Ok(files
        .iter()
        .filter_map(|file| file.strip_suffix("/project.pbxproj"))
        .filter(|dir| dir.ends_with(".xcodeproj"))
        .map(str::to_owned)
        .collect())
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut xcode = Xcode::new(cx);
    for pass in &passes.0 {
        pass.run(&mut xcode)?;
    }
    Ok(xcode.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}

/// `name` in the directory `dir` (empty for the project's root).
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir == "." {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// The directory holding `path`: empty for a file at the root.
pub(crate) fn parent_dir(path: &str) -> String {
    path.rsplit_once('/').map(|(dir, _)| dir.to_owned()).unwrap_or_default()
}

pub(crate) fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
