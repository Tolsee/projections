//! The dependency graph: projects, the locked packages they reach (following
//! each package's extras only where something requests them), stable
//! identities that leave versions out, and the relationships between them.

use crate::model::{DEV, Declaration, Dependency, Locked, Lockfile, OPTIONAL};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod identity;

/// A project: the root, or a uv workspace member.
#[derive(Clone, Debug, Default)]
pub struct Project {
    /// The normalized name; `None` for a project without one (requirements files alone, or a virtual workspace root).
    pub name: Option<String>,
    /// The name as written.
    pub label: Option<String>,
    /// Its directory relative to the root; empty for the root.
    pub directory: String,
    /// Its `pyproject.toml`'s repository path.
    pub manifest: Option<String>,
    /// Its whole `pyproject.toml`, for what a team records beyond the standard tables (`[tool.<team>]`, say).
    pub document: Option<Value>,
    /// Its `version`.
    pub version: Option<String>,
    /// `requires-python` (or Poetry's `python` constraint).
    pub requires_python: Option<String>,
    /// `[build-system] build-backend`.
    pub build_backend: Option<String>,
    /// `[build-system] requires`, sorted.
    pub build_requires: Option<Vec<String>>,
    /// What it declares: its manifest's dependencies, or what the lockfile records it declaring.
    pub declarations: Vec<Declaration>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Project(usize),
    Package(usize),
}

/// What [`graph`] draws.
pub struct Graph {
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// The dependencies no locked package resolves, each its relationship's ID parts.
    pub unresolved: Vec<Value>,
    /// Each project's entity ID, with its index into the projects.
    pub projects: BTreeMap<String, usize>,
    /// Each locked package's entity ID, with its index into the lockfile's packages.
    pub packages: BTreeMap<String, usize>,
}

struct Builder<'a> {
    projects: &'a [Project],
    packages: &'a [Locked],
    /// Normalized project name to project.
    named: BTreeMap<&'a str, usize>,
    /// Normalized name to the locked packages that aren't projects.
    by_name: BTreeMap<&'a str, Vec<usize>>,
}

impl Builder<'_> {
    /// What a dependency points at: the pinned package, a project of that name,
    /// the locked copy of the version (and source) it names, else every locked copy of the name.
    fn resolve(&self, dependency: &Dependency, pinned: Option<usize>) -> Vec<Target> {
        if let Some(index) = pinned {
            return vec![Target::Package(index)];
        }
        if let Some(project) = self.named.get(dependency.name.as_str()) {
            return vec![Target::Project(*project)];
        }
        let Some(copies) = self.by_name.get(dependency.name.as_str()) else {
            return vec![];
        };
        let exact: Vec<Target> = copies
            .iter()
            .filter(|i| Some(&self.packages[**i].version) == dependency.version.as_ref())
            .filter(|i| dependency.source.is_none() || self.packages[**i].source == dependency.source)
            .map(|i| Target::Package(*i))
            .collect();
        if exact.is_empty() {
            copies.iter().map(|i| Target::Package(*i)).collect()
        } else {
            exact
        }
    }

    /// A package's dependencies with its activated extras' dependencies, each with the extra adding it.
    fn active<'b>(&'b self, index: usize, extras: &'b BTreeSet<String>) -> impl Iterator<Item = (Option<&'b str>, &'b Dependency)> {
        let package = &self.packages[index];
        let always = package.dependencies.iter().map(|d| (None, d));
        let added = extras.iter().flat_map(move |extra| {
            package
                .extras
                .get(extra)
                .into_iter()
                .flatten()
                .map(move |d| (Some(extra.as_str()), d))
        });
        always.chain(added)
    }

    /// Every package the projects reach, with the extras something requests of it.
    fn reached(&self) -> BTreeMap<usize, BTreeSet<String>> {
        let mut reached: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
        let mut queue: Vec<(usize, Vec<String>)> = vec![];
        for declaration in self.projects.iter().flat_map(|p| &p.declarations) {
            for target in self.resolve(&declaration.dependency, declaration.pinned) {
                if let Target::Package(index) = target {
                    queue.push((index, declaration.dependency.extras.clone()));
                }
            }
        }
        while let Some((index, extras)) = queue.pop() {
            let first = !reached.contains_key(&index);
            let activated = reached.entry(index).or_default();
            let added: BTreeSet<String> = extras.into_iter().filter(|e| activated.insert(e.clone())).collect();
            let package = &self.packages[index];
            let dependencies = package
                .dependencies
                .iter()
                .filter(|_| first)
                .chain(added.iter().flat_map(|extra| package.extras.get(extra).into_iter().flatten()));
            for dependency in dependencies {
                for target in self.resolve(dependency, None) {
                    if let Target::Package(next) = target {
                        queue.push((next, dependency.extras.clone()));
                    }
                }
            }
        }
        reached
    }
}

/// The graph of `projects` and what `lockfile` resolved for them.
pub fn graph(projects: &[Project], lockfile: Option<&Lockfile>) -> Result<Graph> {
    let (project_ids, owners) = project_identities(projects)?;
    let packages: &[Locked] = lockfile.map_or(&[], |l| &l.packages);
    let named: BTreeMap<&str, usize> = projects
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.name.as_deref().map(|name| (name, i)))
        .collect();
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, package) in packages.iter().enumerate() {
        if !named.contains_key(package.name.as_str()) {
            by_name.entry(&package.name).or_default().push(index);
        }
    }
    let builder = Builder {
        projects,
        packages,
        named,
        by_name,
    };
    let reached = builder.reached();
    let package_ids = identity::identities(packages, &reached);
    let target_id = |target: Target| match target {
        Target::Project(i) => project_ids[i].clone(),
        Target::Package(i) => package_ids[&i].clone(),
    };
    let target_version = |target: Target| match target {
        Target::Project(i) => projects[i].version.clone(),
        Target::Package(i) => Some(packages[i].version.clone()).filter(|v| !v.is_empty()),
    };

    let mut entities = BTreeMap::new();
    for (index, project) in projects.iter().enumerate() {
        let id = &project_ids[index];
        let label = match (&project.label, project.directory.as_str()) {
            (Some(label), _) => label.clone(),
            (None, "") => "(project root)".to_owned(),
            (None, directory) => directory.to_owned(),
        };
        let mut data = json!({"path":if project.directory.is_empty() {"."} else {&project.directory}});
        if let Some(version) = &project.version {
            data["version"] = json!(version);
        }
        if let Some(requires_python) = &project.requires_python {
            data["requiresPython"] = json!(requires_python);
        }
        if let Some(backend) = &project.build_backend {
            data["buildBackend"] = json!(backend);
        }
        if let Some(requires) = &project.build_requires {
            data["buildRequires"] = json!(requires);
        }
        let mut entity = json!({"id":id,"kind":"project","label":label,"data":data,"confidence":"authoritative"});
        if let Some(manifest) = &project.manifest {
            entity["evidence"] = json!([{"kind":"manifest","source":manifest}]);
        }
        entities.insert(id.clone(), entity);
    }
    let lockfile_evidence = json!([{"kind":"lockfile","source":lockfile.map(|l| &l.path)}]);
    for index in reached.keys() {
        let package = &packages[*index];
        let id = &package_ids[index];
        let mut data = json!({});
        if !package.version.is_empty() {
            data["version"] = json!(package.version);
        }
        if let Some(source) = &package.source {
            data["source"] = json!(source);
        }
        entities.insert(
            id.clone(),
            json!({"id":id,"kind":"package","label":package.label,"data":data,"confidence":"authoritative","evidence":lockfile_evidence}),
        );
    }

    // Relationships by the ID their declaration gives them; several share one when a dependency points at several
    // copies of a package, or a list names one package twice for different environments.
    let mut grouped: BTreeMap<String, Vec<(Vec<String>, Value)>> = BTreeMap::new();
    let mut unresolved = vec![];
    let mut relate = |parts: Vec<String>, from: &str, to: String, data: Value, label: Option<&String>, evidence: &Value| {
        let mut relationship =
            json!({"from":from,"to":to,"kind":data["type"],"data":data,"confidence":"authoritative","evidence":evidence});
        if let Some(label) = label {
            relationship["label"] = json!(label);
        }
        grouped
            .entry(format!("dependency:{}", json!(parts)))
            .or_default()
            .push((parts, relationship));
    };
    for (index, project) in projects.iter().enumerate() {
        let from = &project_ids[index];
        for declaration in &project.declarations {
            let dependency = &declaration.dependency;
            let mut parts = vec![owners[index].clone(), declaration.kind.to_owned()];
            parts.extend(declaration.group.clone().or_else(|| declaration.file.clone()));
            parts.push(dependency.name.clone());
            let mut targets = builder.resolve(dependency, declaration.pinned);
            let mut data = data(declaration.kind, dependency);
            match declaration.kind {
                OPTIONAL => data["extra"] = json!(declaration.group),
                DEV => data["group"] = json!(declaration.group),
                _ => {}
            }
            if let Some(file) = &declaration.file {
                data["file"] = json!(file);
            }
            if targets.is_empty() {
                if lockfile.is_some() {
                    unresolved.push(json!(parts));
                }
                let id = format!("package:{}", dependency.name);
                entities
                    .entry(id.clone())
                    .or_insert_with(|| json!({"id":id,"kind":"package","label":dependency.name,"data":{},"confidence":"authoritative"}));
                relate(parts, from, id, data, dependency.specifier.as_ref(), &declaration.evidence);
                continue;
            }
            targets.sort();
            for target in targets {
                let mut data = data.clone();
                if let Some(version) = target_version(target) {
                    data["resolved"] = json!(version);
                }
                relate(
                    parts.clone(),
                    from,
                    target_id(target),
                    data,
                    dependency.specifier.as_ref(),
                    &declaration.evidence,
                );
            }
        }
    }
    for (index, extras) in &reached {
        let from = &package_ids[index];
        for (extra, dependency) in builder.active(*index, extras) {
            let kind = if extra.is_some() { OPTIONAL } else { crate::model::DEPENDENCIES };
            let mut parts = vec![from.clone(), kind.to_owned()];
            parts.extend(extra.map(str::to_owned));
            parts.push(dependency.name.clone());
            let targets = builder.resolve(dependency, None);
            if targets.is_empty() {
                unresolved.push(json!(parts));
                continue;
            }
            let mut data = data(kind, dependency);
            if let Some(extra) = extra {
                data["extra"] = json!(extra);
            }
            for target in targets {
                relate(
                    parts.clone(),
                    from,
                    target_id(target),
                    data.clone(),
                    dependency.specifier.as_ref(),
                    &lockfile_evidence,
                );
            }
        }
    }
    let mut relationships = BTreeMap::new();
    for (id, group) in grouped {
        for (id, mut relationship) in distinct(id, group) {
            relationship["id"] = json!(id);
            relationships.insert(id, relationship);
        }
    }
    Ok(Graph {
        entities: entities.into_values().collect(),
        relationships: relationships.into_values().collect(),
        unresolved,
        projects: project_ids.iter().enumerate().map(|(index, id)| (id.clone(), index)).collect(),
        packages: reached.keys().map(|index| (package_ids[index].clone(), *index)).collect(),
    })
}

/// IDs for relationships whose declarations give them one `id`: one to several copies of a package, or one declared
/// several times for different environments. Identical ones are one. The one to the copy with the plain ID keeps `id`;
/// the others add their target, and those to one target under different conditions add their marker (else their data),
/// so IDs depend neither on the order the lockfile lists copies in nor on one condition overwriting another.
fn distinct(id: String, mut group: Vec<(Vec<String>, Value)>) -> Vec<(String, Value)> {
    let to = |r: &Value| r["to"].as_str().unwrap_or_default().to_owned();
    let variant = |r: &Value| r["data"]["marker"].as_str().map_or_else(|| r["data"].to_string(), str::to_owned);
    let key = |r: &Value| (to(r).len(), to(r), variant(r), r.to_string());
    group.sort_by_key(|(_, r)| key(r));
    group.dedup_by(|(_, a), (_, b)| a == b);
    let mut used = BTreeSet::new();
    let mut ids = vec![];
    for (position, (mut parts, relationship)) in group.into_iter().enumerate() {
        let mut id = id.clone();
        if position > 0 {
            parts.push(to(&relationship));
            id = format!("dependency:{}", json!(parts));
        }
        if used.contains(&id) {
            parts.push(variant(&relationship));
            id = format!("dependency:{}", json!(parts));
        }
        let mut copy = 2;
        while used.contains(&id) {
            id = format!("dependency:{}", json!([&parts[..], &[copy.to_string()]].concat()));
            copy += 1;
        }
        used.insert(id.clone());
        ids.push((id, relationship));
    }
    ids
}

/// A relationship's data: its kind, the requested specifier, the extras it requests and its marker.
fn data(kind: &str, dependency: &Dependency) -> Value {
    let mut data = json!({"type":kind});
    if let Some(specifier) = &dependency.specifier {
        data["version"] = json!(specifier);
    }
    if !dependency.extras.is_empty() {
        data["extras"] = json!(dependency.extras);
    }
    if let Some(marker) = &dependency.marker {
        data["marker"] = json!(marker);
    }
    data
}

/// Each project's ID and the owner its relationships' IDs name: `project:<name>`
/// owned by its name; a root without a name is `project-root`, owned by `.`;
/// a member without one is `project:./<directory>`, owned by `./<directory>`.
fn project_identities(projects: &[Project]) -> Result<(Vec<String>, Vec<String>)> {
    let mut seen: BTreeMap<&str, &Project> = BTreeMap::new();
    let (mut ids, mut owners) = (vec![], vec![]);
    for project in projects {
        let owner = match (&project.name, project.directory.as_str()) {
            (Some(name), _) => {
                if let Some(other) = seen.insert(name, project) {
                    bail!(
                        "Two Python projects are named {name}: {} and {}. Projects are identified by name, so each needs its own",
                        other.manifest.as_deref().unwrap_or("."),
                        project.manifest.as_deref().unwrap_or(".")
                    );
                }
                name.clone()
            }
            (None, "") => {
                ids.push("project-root".to_owned());
                owners.push(".".to_owned());
                continue;
            }
            (None, directory) => format!("./{directory}"),
        };
        ids.push(format!("project:{owner}"));
        owners.push(owner);
    }
    Ok((ids, owners))
}
