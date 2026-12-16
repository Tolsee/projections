//! The core of the `bundler-dependencies` built-in, public so a team composes its own gem conventions on top of it
//! rather than fork it: the gems a Bundler project locks, read from its `Gemfile.lock` (or `gems.locked`) with no Ruby,
//! no Bundler and no network, or what a gem's `*.gemspec` declares when it tracks no lockfile.
//!
//! The built-in is [`defaults`], a composition of named passes over a [`Database`]: [`PASS_FILES`] chooses the lockfile
//! or the gemspec, [`PASS_READ`] reads it into a [`Lockfile`] or a [`Gemspec`], and [`PASS_GRAPH`] draws the project,
//! each gem and what depends on what. A team's conventions are passes of its own: one before [`PASS_GRAPH`] can change
//! what was read; one after it can annotate the gems, with [`Database::locked`] saying which spec and source each
//! package was drawn from. [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_bundler::{PASS_GRAPH, Pass, defaults};
//! use serde_json::json;
//!
//! fn main() -> std::process::ExitCode {
//!     // Gems from the company's own gem server are its own.
//!     let internal = Pass::new("internal-gems", |database| {
//!         let internal: Vec<String> = database
//!             .entities
//!             .iter()
//!             .filter_map(|entity| entity["id"].as_str())
//!             .filter(|id| database.locked(id).is_some_and(|(_, source)| source.remotes.iter().any(|remote| remote.contains("gems.example.com"))))
//!             .map(str::to_owned)
//!             .collect();
//!         for entity in &mut database.entities {
//!             if entity["id"].as_str().is_some_and(|id| internal.iter().any(|known| known == id)) {
//!                 entity["data"]["internal"] = json!(true);
//!             }
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_bundler::main(defaults().after(PASS_GRAPH, [internal]))
//! }
//! ```

mod gemspec;
mod lockfile;
mod passes;

pub use gemspec::{Declared, Gemspec, beside as gemspec_beside, graph as gemspec_graph, parse as parse_gemspec};
pub use lockfile::{Lockfile, Requirement, Source, SourceKind, Spec, parse as parse_lockfile};
pub use passes::{PASS_FILES, PASS_GRAPH, PASS_READ, Pass, Passes, defaults};

use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, extraction, input, key, parent, repository_path};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "bundler-dependencies";

/// The project's entity ID: the application or gem the lockfile (or gemspec) belongs to.
pub const ROOT: &str = "project-root";

/// What the extraction reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A lockfile, by its repository-relative path.
    Lockfile(String),
    /// The gemspec of a gem that tracks no lockfile, by its repository-relative path.
    Gemspec(String),
}

/// What the graph pass draws: [`lockfile_graph`]'s or [`gemspec_graph`]'s.
#[derive(Debug, Default)]
pub struct Graph {
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    pub metadata: Map<String, Value>,
    /// Each locked gem's entity ID, with the index into [`Lockfile::specs`] of the spec it is drawn from.
    pub gems: BTreeMap<String, usize>,
}

/// What passes share: the revision they read, what they read of it, and the entities, relationships and metadata they
/// draw.
pub struct Database<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// What the extraction reads, by [`PASS_FILES`]; none for a revision without a lockfile or a gemspec, whose
    /// extraction is absent.
    pub subject: Option<Subject>,
    /// The lockfile, by [`PASS_READ`] when the subject is one.
    pub lockfile: Option<Lockfile>,
    /// The gemspec, by [`PASS_READ`] when the subject is one.
    pub gemspec: Option<Gemspec>,
    /// Each locked gem's entity ID, with the index into [`Lockfile::specs`] of the spec it is drawn from, by
    /// [`PASS_GRAPH`].
    pub gems: BTreeMap<String, usize>,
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
            subject: None,
            lockfile: None,
            gemspec: None,
            gems: BTreeMap::new(),
            entities: vec![],
            relationships: vec![],
            metadata: Map::new(),
        }
    }

    /// The files pass: `inputs.lockfile`, else `Gemfile.lock` (or `gems.locked` when only it exists) beside the gemspec
    /// `inputs.gemspec` names, or at the root. When that lockfile isn't tracked, the gemspec is the subject: the one
    /// named, or the one beside the lockfile (several there fail, for `inputs.gemspec` to choose).
    pub fn find_files(&mut self) -> Result<()> {
        let cx = self.cx;
        let definition = cx.definition();
        let gemspec = match definition["inputs"].get("gemspec") {
            Some(_) => Some(repository_path(input(definition, "gemspec", None)?)?),
            None => None,
        };
        // A named gemspec's lockfile is the one beside it.
        let directory = gemspec.as_deref().map_or("", |path| directory(parent(path)));
        let beside = |name: &str| {
            if directory.is_empty() {
                name.to_owned()
            } else {
                format!("{directory}/{name}")
            }
        };
        let path = match definition["inputs"].get("lockfile") {
            Some(_) => repository_path(input(definition, "lockfile", None)?)?,
            None if !cx.exists(&beside("Gemfile.lock"))? && cx.exists(&beside("gems.locked"))? => beside("gems.locked"),
            None => beside("Gemfile.lock"),
        };
        // The subject is the lockfile; a gem that tracks none is its gemspec, whose declarations stand in for it.
        if !cx.exists(&path)?
            && let Some(gemspec) = gemspec.map_or_else(|| gemspec::beside(cx, &path), |path| Ok(Some(path)))?
            && cx.subject_exists(&gemspec)?
        {
            self.subject = Some(Subject::Gemspec(gemspec));
            return Ok(());
        }
        // A revision without either (before the project was added, or before it was locked) has no gems.
        if cx.subject_exists(&path)? {
            self.subject = Some(Subject::Lockfile(path));
        }
        Ok(())
    }

    /// The read pass: the subject's lockfile or gemspec. A lockfile Bundler can't have written fails, naming it.
    pub fn read(&mut self) -> Result<()> {
        match &self.subject {
            Some(Subject::Lockfile(path)) => {
                self.lockfile = Some(lockfile::parse(&self.cx.read_source(path)?).with_context(|| format!("Cannot read {path}"))?);
            }
            Some(Subject::Gemspec(path)) => self.gemspec = Some(gemspec::parse(&self.cx.read_source(path)?)),
            None => {}
        }
        Ok(())
    }

    /// The graph pass: the lockfile's graph ([`lockfile_graph`]), or the gemspec's ([`gemspec_graph`]).
    pub fn draw(&mut self) -> Result<()> {
        let graph = match (&self.subject, &self.lockfile, &self.gemspec) {
            (Some(Subject::Lockfile(path)), Some(lockfile), _) => lockfile_graph(lockfile, path),
            (Some(Subject::Gemspec(path)), _, Some(gemspec)) => gemspec_graph(gemspec, path),
            _ => return Ok(()),
        };
        self.entities.extend(graph.entities);
        self.relationships.extend(graph.relationships);
        self.metadata.extend(graph.metadata);
        self.gems.extend(graph.gems);
        Ok(())
    }

    /// The spec a locked gem's entity (`package:rails`) is drawn from, and its source; none for the project, a gem
    /// declared but locked for no platform, or a gemspec's gem.
    pub fn locked(&self, id: &str) -> Option<(&Spec, &Source)> {
        let lockfile = self.lockfile.as_ref()?;
        let spec = lockfile.specs.get(*self.gems.get(id)?)?;
        Some((spec, lockfile.sources.get(spec.source)?))
    }
}

/// A gem's entity ID, `package:<name>`, as the built-in draws it; two versions of one name in one lockfile, which
/// Bundler never writes, are told apart with `@<version>`.
pub fn package_id(name: &str) -> String {
    key(&["package", name])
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

/// The object `value` is, or an empty one.
pub(crate) fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// A directory as a prefix: empty for the repository's root.
fn directory(parent: &str) -> &str {
    match parent {
        "." => "",
        directory => directory,
    }
}

/// The Gemfile a lockfile locks: `Gemfile` for `Gemfile.lock`, `gems.rb` for
/// `gems.locked`, and `x.gemfile` for any other `x.gemfile.lock`.
pub fn manifest(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name {
        "gems.locked" => "gems.rb".to_owned(),
        _ => name.strip_suffix(".lock").unwrap_or(name).to_owned(),
    }
}

/// Whether a `PATH` source's directory, relative to the lockfile's `directory`, stays inside the repository: such a
/// gem is one of the project's own, a workspace member.
pub fn inside(directory: &str, path: &str) -> bool {
    if path.starts_with('/') || path.starts_with('~') || path.contains(':') {
        return false;
    }
    let mut depth = directory.split('/').filter(|part| !part.is_empty()).count() as isize;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => depth -= 1,
            _ => depth += 1,
        }
        if depth < 0 {
            return false;
        }
    }
    true
}

/// One gem: a locked name with all the specs that lock it for different platforms.
struct Locked<'a> {
    id: String,
    /// The index of its first spec, the `ruby` platform's when there is one.
    first: usize,
    dependencies: Vec<&'a Requirement>,
}

/// A lockfile's dependency graph, for the lockfile at `path`: the project, each locked gem with its version and source,
/// and `depends-on` relationships from the project to each gem the Gemfile declares and from each gem to what it
/// depends on.
pub fn lockfile_graph(lockfile: &Lockfile, path: &str) -> Graph {
    let directory = directory(parent(path));
    let evidence = |line: usize| json!([{"kind": "lockfile", "source": path, "location": {"line": line}}]);

    // Specs of one name, version and source are one gem whatever platforms lock it, the `ruby` platform's first.
    let mut grouped: BTreeMap<(&str, &str, usize), Vec<usize>> = BTreeMap::new();
    for (index, spec) in lockfile.specs.iter().enumerate() {
        grouped.entry((&spec.name, &spec.version, spec.source)).or_default().push(index);
    }
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, ..) in grouped.keys() {
        *names.entry(name).or_default() += 1;
    }
    let mut gems: Vec<Locked> = vec![];
    for ((name, version, _), mut specs) in grouped {
        let spec = |index: &usize| &lockfile.specs[*index];
        specs.sort_by(|a, b| spec(a).platform.cmp(&spec(b).platform).then(spec(a).line.cmp(&spec(b).line)));
        let mut seen = BTreeSet::new();
        let dependencies = specs
            .iter()
            .flat_map(|index| &spec(index).dependencies)
            .filter(|dependency| seen.insert(dependency.name.as_str()))
            .collect();
        // Bundler locks one version of a gem, so the name is its identity and an upgrade is one modified package.
        let id = if names[name] > 1 {
            format!("{}@{}", package_id(name), projections_extractor_sdk::percent(version))
        } else {
            package_id(name)
        };
        gems.push(Locked {
            id,
            first: specs[0],
            dependencies,
        });
    }
    let first = |gem: &Locked| &lockfile.specs[gem.first];
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, gem) in gems.iter().enumerate() {
        by_name.entry(&first(gem).name).or_default().push(index);
    }

    let mut root_data = json!({"path": if directory.is_empty() { "." } else { directory }, "platforms": lockfile.platforms});
    if let Some(ruby) = &lockfile.ruby {
        root_data["ruby"] = json!(ruby);
    }
    if let Some(bundler) = &lockfile.bundler {
        root_data["bundler"] = json!(bundler);
    }
    let mut entities = vec![json!({
        "id": ROOT, "kind": "project", "label": manifest(path), "data": root_data, "confidence": "authoritative",
        "evidence": [{"kind": "lockfile", "source": path}]
    })];
    let mut members = vec![];
    for (index, gem) in gems.iter().enumerate() {
        let spec = first(gem);
        let source = &lockfile.sources[spec.source];
        let remote = source.remotes.join(" ");
        let mut data = json!({"version": spec.version});
        match source.kind {
            SourceKind::Gem => data["source"] = json!(remote),
            SourceKind::Git => {
                data["source"] = json!(format!("git+{remote}"));
                for option in ["revision", "branch", "tag", "ref", "glob"] {
                    if let Some(value) = source.options.get(option) {
                        data[option] = json!(value);
                    }
                }
            }
            SourceKind::Path => {
                data["source"] = json!(remote);
                if inside(directory, &remote) {
                    data["workspaceMember"] = json!(true);
                    members.push(index);
                }
            }
            SourceKind::Plugin => {
                data["source"] = json!(remote);
                if let Some(kind) = source.options.get("type") {
                    data["plugin"] = json!(kind);
                }
            }
        }
        entities.push(json!({"id": gem.id, "kind": "package", "label": spec.name, "data": data, "confidence": "authoritative", "evidence": evidence(spec.line)}));
    }

    let mut relationships: BTreeMap<String, Value> = BTreeMap::new();
    let mut relate = |from: &str, to: &str, requirement: Option<&Requirement>, indirect: bool, line: Option<usize>| {
        let id = key(&["depends-on", from, to]);
        let mut relationship = json!({"id": id, "kind": "depends-on", "from": from, "to": to, "confidence": "authoritative"});
        let mut data = json!({});
        if let Some(constraint) = requirement.and_then(|r| r.constraint.as_ref()) {
            relationship["label"] = json!(constraint);
            data["version"] = json!(constraint);
        }
        if indirect {
            data["indirect"] = json!(true);
        }
        relationship["data"] = data;
        relationship["evidence"] = match line {
            Some(line) => evidence(line),
            None => json!([{"kind": "lockfile", "source": path}]),
        };
        relationships.entry(id).or_insert(relationship);
    };
    let mut unresolved = vec![];
    let mut reached: BTreeSet<usize> = BTreeSet::new();
    let mut queue: VecDeque<usize> = VecDeque::new();
    for declared in &lockfile.dependencies {
        match by_name.get(declared.name.as_str()) {
            Some(targets) => {
                for target in targets {
                    relate(ROOT, &gems[*target].id, Some(declared), false, Some(declared.line));
                    queue.push_back(*target);
                }
            }
            None => {
                // Declared but locked for none of the lockfile's platforms (`tzinfo-data` for Windows, say): shown with
                // its requirement and no version.
                let id = package_id(&declared.name);
                if !entities.iter().any(|entity| entity["id"] == id.as_str()) {
                    entities.push(json!({"id": id, "kind": "package", "label": declared.name, "data": {}, "confidence": "authoritative"}));
                }
                relate(ROOT, &id, Some(declared), false, Some(declared.line));
                unresolved.push(json!([ROOT, declared.name]));
            }
        }
    }
    queue.extend(members.iter().copied());
    while let Some(index) = queue.pop_front() {
        if !reached.insert(index) {
            continue;
        }
        let gem = &gems[index];
        for dependency in &gem.dependencies {
            match by_name.get(dependency.name.as_str()) {
                Some(targets) => {
                    for target in targets {
                        relate(&gem.id, &gems[*target].id, Some(dependency), false, Some(dependency.line));
                        queue.push_back(*target);
                    }
                }
                None if dependency.name == "bundler" => {}
                None => unresolved.push(json!([gem.id, dependency.name])),
            }
        }
    }
    // Locked but reached from nothing the Gemfile declares (a lockfile edited by hand, or out of date): kept, under the project.
    for (index, gem) in gems.iter().enumerate() {
        if !reached.contains(&index) {
            relate(ROOT, &gem.id, None, true, None);
            for dependency in &gem.dependencies {
                if let Some(targets) = by_name.get(dependency.name.as_str()) {
                    for target in targets {
                        relate(&gem.id, &gems[*target].id, Some(dependency), false, Some(dependency.line));
                    }
                }
            }
        }
    }

    entities.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let limitations = [
        "Gemfile.lock records neither Gemfile groups (development, test) nor platform conditions, so every declared gem is drawn as a dependency of the project; the Gemfile itself, Ruby code, isn't read.",
        "A gem locked for several platforms (nokogiri for x86_64-linux and arm64-darwin) is one package, with the dependencies of every platform.",
    ];
    Graph {
        entities,
        relationships: relationships.into_values().collect(),
        metadata: object(json!({"lockfile": path, "unresolved": unresolved, "limitations": limitations})),
        gems: gems.into_iter().map(|gem| (gem.id, gem.first)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_sources_inside_the_repository_are_its_own_gems() {
        assert!(inside("", "."));
        assert!(inside("apps/web", "../../engines/billing"));
        assert!(!inside("apps/web", "../../../shared"));
        assert!(!inside("", "/opt/gems/thing"));
        assert_eq!(manifest("apps/web/Gemfile.lock"), "Gemfile");
        assert_eq!(manifest("gems.locked"), "gems.rb");
        assert_eq!(manifest("gemfiles/rails_7.gemfile.lock"), "rails_7.gemfile");
    }
}
