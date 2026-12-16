//! The graph of the projects and what the lockfile locks for them: each project's declared dependencies, each locked
//! package's own, and the locked packages nothing declared reaches.

use crate::entities::{local, locked_entity, project_entity};
use crate::read::{Dependency, Locked};
use crate::{Project, ROOT};
use projections_extractor_sdk::key;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What [`graph`] draws.
#[derive(Debug, Default)]
pub struct Graph {
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    pub metadata: Map<String, Value>,
    /// Each locked package's entity ID, with its index into the lockfile's packages.
    pub packages: BTreeMap<String, usize>,
}

/// The dependency graph of `projects` (the root first) with what the lockfile at `lock_path` locks (`locked`, none
/// without one): each project's declared dependencies, each locked package's own, and the locked packages nothing
/// declared reaches.
pub fn graph(projects: &[Project], locked: Option<&[Locked]>, lock_path: &str) -> Graph {
    let mut projects = projects.to_vec();
    let lockfile = locked.unwrap_or_default();
    // A path or umbrella dependency is the project's own code, which Mix never locks: a lock entry of its name is
    // stale (left from before it became local), and the declaration wins.
    let own: BTreeSet<String> = projects
        .iter()
        .flat_map(|project| project.dependencies.iter().flatten())
        .filter(|dependency| dependency.path.is_some() || dependency.in_umbrella)
        .map(|dependency| dependency.name.clone())
        .collect();
    let locked: Vec<&Locked> = lockfile.iter().filter(|l| !own.contains(&l.name)).collect();
    let by_name: BTreeMap<&str, usize> = locked.iter().enumerate().map(|(i, l)| (l.name.as_str(), i)).collect();
    let package_id = |name: &str| key(&["package", name]);
    let project_by_label: BTreeMap<String, String> = projects.iter().map(|p| (p.label.clone(), p.id.clone())).collect();
    let project_by_directory: BTreeMap<String, String> = projects.iter().map(|p| (p.directory.clone(), p.id.clone())).collect();
    let lock_evidence = |line: usize| json!([{"kind": "lockfile", "source": lock_path, "location": {"line": line}}]);

    let mut entities: BTreeMap<String, Value> = BTreeMap::new();
    let mut packages: BTreeMap<String, usize> = BTreeMap::new();
    // Each lock entry's index in the whole lockfile, which `locked` leaves the stale entries out of.
    let positions: BTreeMap<&str, usize> = lockfile
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.name.as_str(), index))
        .collect();
    let mut relationships: BTreeMap<String, Value> = BTreeMap::new();
    let mut unresolved = vec![];
    let mut limitations = vec![];
    let relate = |relationships: &mut BTreeMap<String, Value>, from: &str, to: &str, data: Value, evidence: Value| {
        let id = key(&["depends-on", from, to]);
        let mut relationship = json!({"id": id, "kind": "depends-on", "from": from, "to": to, "data": data, "confidence": "authoritative", "evidence": evidence});
        if let Some(requirement) = relationship["data"]["version"].as_str() {
            relationship["label"] = json!(requirement);
        }
        relationships.entry(id).or_insert(relationship);
    };
    let declared_data = |dependency: &Dependency| {
        let mut data = json!({});
        if let Some(requirement) = &dependency.requirement {
            data["version"] = json!(requirement);
        }
        if !dependency.only.is_empty() {
            data["only"] = json!(dependency.only);
        }
        if dependency.optional {
            data["optional"] = json!(true);
        }
        data
    };

    // Whether reading saw every declaration that can pull in a locked package: every project's manifest and deps,
    // and every path dependency's own project. Only then is a locked package nothing reaches known to be stale.
    let mut complete = projects.iter().all(|p| p.manifest.is_some() && p.dependencies.is_some())
        && projects.iter().all(|project| {
            project
                .dependencies
                .iter()
                .flatten()
                .filter_map(|d| d.path.as_deref())
                .all(|path| local(&project.directory, path).is_some_and(|directory| project_by_directory.contains_key(&directory)))
        });
    if let Some(limitation) = guess_root_dependencies(&mut projects, &locked) {
        limitations.push(limitation);
        complete = false;
    }
    let mut queue: VecDeque<usize> = VecDeque::new();
    for project in &projects {
        for dependency in project.dependencies.iter().flatten() {
            let evidence = json!([{"kind": "manifest", "source": project.manifest.as_deref().unwrap_or(lock_path)}]);
            let sibling = if dependency.in_umbrella {
                project_by_label.get(&dependency.name)
            } else {
                dependency
                    .path
                    .as_deref()
                    .and_then(|path| local(&project.directory, path))
                    .and_then(|directory| project_by_directory.get(&directory))
            };
            let to = if let Some(sibling) = sibling {
                sibling.clone()
            } else if let Some(index) = by_name.get(dependency.name.as_str()) {
                queue.push_back(*index);
                package_id(&dependency.name)
            } else {
                // A path dependency, which Mix never locks, or one the lockfile doesn't have yet: shown with its requirement.
                let id = package_id(&dependency.name);
                let data = match &dependency.path {
                    Some(path) => json!({"source": path}),
                    None => {
                        if !locked.is_empty() && !dependency.in_umbrella {
                            unresolved.push(json!([project.id, dependency.name]));
                        }
                        json!({})
                    }
                };
                entities.entry(id.clone()).or_insert_with(
                    || json!({"id": id, "kind": "package", "label": dependency.name, "data": data, "confidence": "authoritative"}),
                );
                id
            };
            relate(&mut relationships, &project.id, &to, declared_data(dependency), evidence);
        }
    }
    let mut reached = BTreeSet::new();
    while let Some(index) = queue.pop_front() {
        if !reached.insert(index) {
            continue;
        }
        let package = &locked[index];
        for dependency in &package.dependencies {
            match by_name.get(dependency.name.as_str()) {
                Some(target) => {
                    let mut data = declared_data(dependency);
                    data.as_object_mut().unwrap().remove("only");
                    relate(
                        &mut relationships,
                        &package_id(&package.name),
                        &package_id(&dependency.name),
                        data,
                        lock_evidence(package.line),
                    );
                    queue.push_back(*target);
                }
                // An optional dependency nothing else asks for isn't installed.
                None if dependency.optional => {}
                None => unresolved.push(json!([package_id(&package.name), dependency.name])),
            }
        }
    }
    // Locked, but reached from nothing a project declares: what a Git or path dependency needs (mix.lock doesn't
    // record a Git dependency's dependencies; a path dependency's manifest outside the projects isn't read), or stale
    // entries (a dependency removed, or no longer needed by the package that pulled it in), which Mix doesn't install.
    // Neither is a dependency the project declares, so neither hangs from it: when reading saw every declaration they
    // are stale and left out; otherwise they are kept, unconnected and marked unreferenced.
    let complete = complete && !locked.iter().any(|l| l.scm == "git");
    let mut stale = BTreeSet::new();
    for (index, package) in locked.iter().enumerate() {
        if reached.contains(&index) {
            continue;
        }
        if complete {
            stale.insert(package.name.clone());
            continue;
        }
        for dependency in &package.dependencies {
            if by_name.contains_key(dependency.name.as_str()) {
                let mut data = declared_data(dependency);
                data.as_object_mut().unwrap().remove("only");
                relate(
                    &mut relationships,
                    &package_id(&package.name),
                    &package_id(&dependency.name),
                    data,
                    lock_evidence(package.line),
                );
            }
        }
    }
    for (index, package) in locked.iter().enumerate() {
        if stale.contains(&package.name) {
            continue;
        }
        let mut entity = locked_entity(package, lock_evidence(package.line));
        if !reached.contains(&index) {
            entity["data"]["unreferenced"] = json!(true);
        }
        let id = entity["id"].as_str().unwrap_or_default().to_owned();
        if let Some(position) = positions.get(package.name.as_str()) {
            packages.insert(id.clone(), *position);
        }
        entities.insert(id, entity);
    }
    // An umbrella's root that declares nothing of its own is only where its applications live.
    let root_used = relationships.values().any(|r| r["from"] == ROOT || r["to"] == ROOT);
    for (index, project) in projects.iter().enumerate() {
        if index == 0 && projects.len() > 1 && !root_used {
            continue;
        }
        let entity = project_entity(project);
        entities.insert(project.id.clone(), entity);
    }
    for project in projects.iter().skip(1).filter(|p| p.dependencies.is_none()) {
        limitations.push(format!(
            "{}'s dependencies are built by code that reading can't follow, so its own declarations are left out.",
            project.manifest.as_deref().unwrap_or(&project.directory)
        ));
    }
    for project in projects.iter().filter(|p| p.dependencies.iter().flatten().any(|d| d.dynamic)) {
        limitations.push(format!(
            "{} writes some requirements or options as code (`@version`), which reading leaves out; those dependencies show without them.",
            project.manifest.as_deref().unwrap_or(&project.directory)
        ));
    }
    if locked.iter().any(|l| l.scm == "git") {
        limitations.push(
            "mix.lock doesn't record what a Git dependency depends on, so the packages only it needs are reached from nothing.".to_owned(),
        );
    }
    limitations.push(
        "Every dependency is included whatever its environment (`only: :test`, recorded as `only`) or target; mix.exs is read, never run."
            .to_owned(),
    );
    if !complete && reached.len() < locked.len() {
        limitations.push(
            "Locked packages nothing declared reaches are drawn unconnected, marked unreferenced: a Git or path dependency, or a deps list reading can't follow, may need them, or they are stale."
                .to_owned(),
        );
    }
    if !stale.is_empty() {
        limitations.push(
            "Locked packages nothing declared reaches are stale entries Mix doesn't install (`mix deps.unlock --unused` removes them): they are left out and listed in metadata.stale."
                .to_owned(),
        );
    }
    let mut metadata = json!({"unresolved": unresolved, "limitations": limitations});
    if !stale.is_empty() {
        metadata["stale"] = json!(stale);
    }
    if !lockfile.is_empty() {
        metadata["lockfile"] = json!(lock_path);
    }
    Graph {
        entities: entities.into_values().collect(),
        relationships: relationships.into_values().collect(),
        metadata: crate::object(metadata),
        packages,
    }
}

/// Without a readable deps list, the root depends on what no locked package does: those, at least, Mix only locks
/// because a project declares them. Returns the limitation that says so.
fn guess_root_dependencies(projects: &mut [Project], locked: &[&Locked]) -> Option<String> {
    if projects[0].dependencies.is_some() || locked.is_empty() {
        return None;
    }
    let needed: BTreeSet<&str> = locked.iter().flat_map(|l| &l.dependencies).map(|d| d.name.as_str()).collect();
    projects[0].dependencies = Some(
        locked
            .iter()
            .filter(|l| !needed.contains(l.name.as_str()))
            .map(|l| Dependency {
                name: l.name.clone(),
                ..Default::default()
            })
            .collect(),
    );
    Some(format!(
        "{}'s dependencies are built by code that reading can't follow, so the project depends on the locked packages no other package depends on.",
        projects[0].manifest.as_deref().unwrap_or("mix.exs")
    ))
}
