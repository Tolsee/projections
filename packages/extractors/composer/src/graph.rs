//! The repository's Composer projects and the packages they need, as one dependency graph.
//!
//! Each requirement is resolved by the rules in [`Resolver::resolve`]; the locked packages each lockfile adds are drawn
//! with what they require in turn.

use crate::data::{locked_data, project_data};
use crate::identity::{self, Packages};
use crate::manifest::{Manifest, REQUIRE, REQUIRE_DEV, Requirement, is_platform};
use crate::paths::shown;
use crate::resolve::{Lock, Locking, Resolution, Resolver, Target, governing};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A runtime dependency: `require`, of a project or a locked package.
const RUNTIME: &str = "depends-on";
/// A development dependency: a project's `require-dev`.
const DEVELOPMENT: &str = "devDependencies";
/// A project standing in for another project, which it `replace`s: a split monorepo's root, say.
const REPLACES: &str = "replaces";

/// A project's requirement fields, and the relationship each draws.
const FIELDS: [(&str, &str); 2] = [(REQUIRE, RUNTIME), (REQUIRE_DEV, DEVELOPMENT)];

/// The graph's entities and relationships, what each is drawn from, and the requirements that resolved to nothing a
/// lockfile locks.
pub struct Graph {
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// The requirements that resolved to nothing a lockfile locks, as `[from ID, name]`.
    pub unresolved: Vec<Value>,
    /// Names several projects share, each with their directories.
    pub shared_names: Vec<(String, Vec<String>)>,
    /// Each project's entity ID, with its index into the projects.
    pub projects: BTreeMap<String, usize>,
    /// Each locked package's entity ID, with its lock's index and its index in that lock's packages.
    pub packages: BTreeMap<String, (usize, usize)>,
}

/// Relationships and entities, as they are drawn.
struct Drawing<'a> {
    resolver: &'a Resolver<'a>,
    projects: &'a [Manifest],
    packages: Packages,
    project_ids: Vec<String>,
    entities: BTreeMap<String, Value>,
    relationships: BTreeMap<String, Value>,
    unresolved: BTreeSet<(String, String)>,
    /// Each locked package drawn, by entity ID.
    locked: BTreeMap<String, (usize, usize)>,
}

impl<'a> Drawing<'a> {
    fn id(&self, target: Target<'a>) -> String {
        match target {
            Target::Project(project) => self.project_ids[project].clone(),
            Target::Locked(lock, index) => {
                let lock = &self.resolver.locks[lock];
                self.packages.id(&lock.lockfile.packages[index].name, Some(&lock.directory))
            }
            Target::Unlocked(name) => self.packages.id(name, None),
        }
    }

    /// The name a target goes by: a project's or a locked package's own name, or the name an unlocked package was
    /// required by.
    fn name(&self, target: Target<'a>, projects: &'a [Manifest]) -> Option<&'a str> {
        match target {
            Target::Project(project) => projects[project].name.as_deref(),
            Target::Locked(lock, index) => Some(self.resolver.locks[lock].lockfile.packages[index].name.as_str()),
            Target::Unlocked(name) => Some(name),
        }
    }

    /// Draws a relationship, `<kind>:<from>:<to>`. One that names its target by another name, which it replaces or
    /// provides (`psr/log-implementation` for Monolog), is `<kind>:<from>:<to>:<name>` with that name as `data.name`,
    /// so requiring the package both by its own name and by the one it provides draws both, each with its constraint.
    fn relate(&mut self, (kind, from, to): (&str, &str, &str), by: Option<&str>, mut data: Value, label: Option<&str>, evidence: Value) {
        let id = match by {
            Some(name) => {
                data["name"] = json!(name);
                projections_extractor_sdk::key(&[kind, from, to, name])
            }
            None => projections_extractor_sdk::key(&[kind, from, to]),
        };
        let mut relationship =
            json!({"id": id, "kind": kind, "from": from, "to": to, "data": data, "confidence": "authoritative", "evidence": [evidence]});
        if let Some(label) = label {
            relationship["label"] = json!(label);
        }
        self.relationships.entry(id).or_insert(relationship);
    }

    /// Draws `from`'s requirement on `requirement`, resolved with `lock`, as `kind`; returns the locked packages it
    /// reached. One the lockfile only lends ([`Locking::Borrowed`]) is drawn to what it names, without the version
    /// locked, and is never unresolved.
    fn require(
        &mut self,
        kind: &str,
        from: (&str, Target<'a>),
        (lock, locking): (Option<usize>, Locking),
        requirement: &'a Requirement,
        evidence: &Value,
    ) -> Vec<(usize, usize)> {
        let resolver = self.resolver;
        let Resolution::To(targets) = resolver.resolve(lock, requirement) else {
            return vec![];
        };
        let mut reached = vec![];
        for (target, mut version) in targets {
            if target == from.1 {
                continue;
            }
            if locking == Locking::Borrowed {
                version = None;
            } else if matches!(target, Target::Unlocked(_)) && lock.is_some() {
                self.unresolved.insert((from.0.to_owned(), requirement.name.clone()));
            } else if let Target::Locked(lock, index) = target {
                reached.push((lock, index));
            }
            let to = self.id(target);
            if let Target::Unlocked(name) = target {
                self.entities.entry(to.clone()).or_insert_with(|| {
                    json!({"id": to, "kind": "package", "label": name, "data": {}, "confidence": "authoritative", "evidence": [evidence.clone()]})
                });
            }
            let mut data = json!({"version": requirement.constraint});
            if let Some(version) = version {
                data["resolved"] = json!(version);
            }
            let by = (self.name(target, self.projects) != Some(requirement.name.as_str())).then_some(requirement.name.as_str());
            self.relate((kind, from.0, &to), by, data, Some(&requirement.constraint), evidence.clone());
        }
        reached
    }
}

/// The repository's package IDs (see [`Packages`]), knowing what its lockfiles lock.
fn packages(resolver: &Resolver) -> Packages {
    let mut packages = Packages::new(resolver.locks.len());
    for lock in resolver.locks {
        for (index, package) in lock.lockfile.packages.iter().enumerate() {
            if lock.local[index].is_none() {
                packages.lock(&package.name);
            }
        }
    }
    packages
}

impl<'a> Drawing<'a> {
    /// Each project's card, its requirements and what it replaces; returns the locked packages its requirements reach.
    fn projects(&mut self, governing: &[Option<usize>]) -> Vec<(usize, usize)> {
        let (resolver, projects) = (self.resolver, self.projects);
        let mut reached = vec![];
        for (project, manifest) in projects.iter().enumerate() {
            let id = self.project_ids[project].clone();
            let lockfile = governing[project].map(|lock| resolver.locks[lock].lockfile.path.as_str());
            let label = manifest.name.clone().unwrap_or_else(|| manifest.path.clone());
            let data = project_data(manifest, lockfile, resolver);
            self.entities.insert(
                id.clone(),
                json!({"id": id, "kind": "project", "label": label, "data": data, "confidence": "authoritative", "evidence": [manifest.evidence(&[])]}),
            );
            let own = governing[project].is_some_and(|lock| resolver.locks[lock].project == project);
            for (field, kind) in FIELDS {
                let requirements = if field == REQUIRE {
                    &manifest.require
                } else {
                    &manifest.require_dev
                };
                let locking = if field == REQUIRE_DEV && !own {
                    Locking::Borrowed
                } else {
                    Locking::Resolved
                };
                for requirement in requirements.iter().filter(|requirement| !is_platform(&requirement.name)) {
                    let evidence = manifest.evidence(&[field, &requirement.written]);
                    let from = (id.as_str(), Target::Project(project));
                    reached.extend(self.require(kind, from, (governing[project], locking), requirement, &evidence));
                }
            }
            for replace in &manifest.replace {
                let Some(&other) = resolver.by_name.get(replace.name.as_str()).filter(|other| **other != project) else {
                    continue;
                };
                let evidence = manifest.evidence(&["replace", &replace.written]);
                let to = self.project_ids[other].clone();
                let data = json!({"version": replace.constraint});
                self.relate((REPLACES, &id, &to), None, data, Some(&replace.constraint), evidence);
            }
        }
        reached
    }

    /// Every package each lockfile locks, and what it requires in turn.
    fn locked(&mut self) {
        let resolver = self.resolver;
        for (lock_index, lock) in resolver.locks.iter().enumerate() {
            for (index, package) in lock.lockfile.packages.iter().enumerate() {
                if lock.local[index].is_some() {
                    continue;
                }
                let id = self.id(Target::Locked(lock_index, index));
                let evidence = lock.lockfile.evidence(package.line);
                let entity = json!({"id": id, "kind": "package", "label": package.name, "data": locked_data(package), "confidence": "authoritative", "evidence": [evidence.clone()]});
                self.entities.insert(id.clone(), entity);
                self.locked.insert(id.clone(), (lock_index, index));
                for requirement in package.require.iter().filter(|requirement| !is_platform(&requirement.name)) {
                    let from = (id.as_str(), Target::Locked(lock_index, index));
                    self.require(RUNTIME, from, (Some(lock_index), Locking::Resolved), requirement, &evidence);
                }
            }
        }
    }

    /// Locked packages reached from no requirement, starting from `seeds` (a lockfile out of date with its manifests):
    /// kept, as indirect dependencies of their lockfile's project.
    fn unreached(&mut self, seeds: Vec<(usize, usize)>) {
        let resolver = self.resolver;
        let mut queue = VecDeque::from(seeds);
        let mut reached: BTreeSet<(usize, usize)> = BTreeSet::new();
        while let Some((lock, index)) = queue.pop_front() {
            if !reached.insert((lock, index)) {
                continue;
            }
            for requirement in &resolver.locks[lock].lockfile.packages[index].require {
                if let Resolution::To(targets) = resolver.resolve(Some(lock), requirement) {
                    queue.extend(targets.into_iter().filter_map(|(target, _)| match target {
                        Target::Locked(lock, index) => Some((lock, index)),
                        _ => None,
                    }));
                }
            }
        }
        for (lock_index, lock) in resolver.locks.iter().enumerate() {
            for (index, package) in lock.lockfile.packages.iter().enumerate() {
                if lock.local[index].is_none() && !reached.contains(&(lock_index, index)) {
                    let (from, to) = (self.project_ids[lock.project].clone(), self.id(Target::Locked(lock_index, index)));
                    let evidence = lock.lockfile.evidence(package.line);
                    self.relate((RUNTIME, &from, &to), None, json!({"indirect": true}), None, evidence);
                }
            }
        }
    }
}

/// Names several projects share, each with their directories.
fn shared_names(projects: &[Manifest]) -> Vec<(String, Vec<String>)> {
    let mut shared: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for project in projects {
        if let Some(name) = &project.name {
            shared.entry(name).or_default().push(shown(&project.directory).to_owned());
        }
    }
    shared
        .into_iter()
        .filter(|(_, directories)| directories.len() > 1)
        .map(|(name, directories)| (name.to_owned(), directories))
        .collect()
}

/// The repository's dependency graph: each project in `projects` (sorted by directory) and what it requires, resolved
/// with `locks`, and every package each lockfile locks with what it requires in turn.
pub fn graph<'a>(projects: &'a [Manifest], locks: &'a [Lock]) -> Graph {
    let resolver = Resolver::new(projects, locks);
    let governing = governing(projects, locks);
    let mut drawing = Drawing {
        resolver: &resolver,
        projects,
        packages: packages(&resolver),
        project_ids: projects.iter().map(|project| identity::project(&project.directory)).collect(),
        entities: BTreeMap::new(),
        relationships: BTreeMap::new(),
        unresolved: BTreeSet::new(),
        locked: BTreeMap::new(),
    };
    let reached = drawing.projects(&governing);
    drawing.locked();
    drawing.unreached(reached);
    Graph {
        entities: drawing.entities.into_values().collect(),
        relationships: drawing.relationships.into_values().collect(),
        unresolved: drawing.unresolved.into_iter().map(|(from, name)| json!([from, name])).collect(),
        shared_names: shared_names(projects),
        projects: drawing.project_ids.into_iter().enumerate().map(|(index, id)| (id, index)).collect(),
        packages: drawing.locked,
    }
}
