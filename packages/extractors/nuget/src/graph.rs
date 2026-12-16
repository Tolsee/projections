//! The graph pass: each project, its target frameworks, the packages and project references each resolves, and the
//! links between them.

use crate::Dependencies;
use crate::constants::{
    DEPENDS_ON, DIRECT_DEPENDENCY, LIBRARY_PREFIX, PACKAGE, PROJECT, PROJECT_PREFIX, PROJECT_REFERENCE, REFERENCES_PROJECT, RESOLVED,
    TARGET_FRAMEWORK, TARGET_PREFIX, TARGETS,
};
use crate::paths::{joined, labels};
use anyhow::Result;
use projections_extractor_sdk::key;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// The ID of the project at `path`, relative to the project examined.
pub fn project_id(path: &str) -> String {
    key(&[PROJECT_PREFIX, path])
}

/// The ID of the project at `path`'s target `target` (`net8.0`, `net8.0/linux-x64`).
pub fn target_id(path: &str, target: &str) -> String {
    key(&[TARGET_PREFIX, path, target])
}

/// The ID of the package or project reference named `name` that the project at `path`'s target `target` resolves.
/// NuGet IDs are case-insensitive, and the version is data, so a version bump is one modified package.
pub fn library_id(path: &str, target: &str, name: &str) -> String {
    key(&[LIBRARY_PREFIX, path, target, &name.to_lowercase()])
}

impl Dependencies<'_> {
    /// The graph pass: each project, labelled with its name (and, where several share it, the fewest trailing
    /// directories of its path that tell them apart), each of its targets, the packages and project references each
    /// resolves, their dependencies, the target's direct dependencies, and the project each project reference is.
    pub fn draw(&mut self) -> Result<()> {
        let mut names = vec![];
        for project in &self.projects {
            names.push(project.name()?.to_owned());
        }
        let paths: Vec<&str> = self.projects.iter().map(|project| project.path.as_str()).collect();
        let labels = labels(&names.iter().map(String::as_str).collect::<Vec<_>>(), &paths);
        // A project reference names the project file relative to the referencing project's directory.
        let by_path: BTreeMap<&str, String> = paths.iter().map(|path| (*path, project_id(path))).collect();
        let mut by_name: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (name, path) in names.iter().zip(&paths) {
            by_name.entry(name.to_lowercase()).or_default().push(path);
        }
        let (mut entities, mut relationships) = (vec![], vec![]);
        for ((project, name), label) in self.projects.iter().zip(&names).zip(&labels) {
            let path = project.path.as_str();
            let project_id = project_id(path);
            entities.push(entity(&project_id, PROJECT, label, json!({"name": name, "path": path})));
            for target in project.targets()? {
                let framework_id = target_id(path, &target.name);
                let data = json!({"framework": target.framework});
                entities.push(entity(&framework_id, TARGET_FRAMEWORK, &target.name, data));
                relationships.push(projections_extractor_sdk::relationship(TARGETS, &project_id, &framework_id));
                let mut packages = BTreeMap::new();
                let mut project_references = BTreeSet::new();
                for library in &target.libraries {
                    let id = library_id(path, &target.name, &library.name);
                    packages.insert(library.name.to_lowercase(), id.clone());
                    let kind = if library.is_project() { PROJECT_REFERENCE } else { PACKAGE };
                    let data = json!({"version": library.version, "target": target.name, "type": library.kind});
                    entities.push(entity(&id, kind, &library.name, data));
                    relationships.push(projections_extractor_sdk::relationship(RESOLVED, &framework_id, &id));
                    if !library.is_project() {
                        continue;
                    }
                    project_references.insert(library.name.to_lowercase());
                    // The project it references, by its path; else by its name, when only one project has it.
                    // `path` can name a project.json beside the project file `msbuildProject` names.
                    let referenced = library
                        .reference
                        .as_deref()
                        .and_then(|relative| joined(&project.file, relative))
                        .and_then(|referenced| by_path.get(referenced.as_str()).cloned())
                        .or_else(|| match by_name.get(&library.name.to_lowercase()).map(Vec::as_slice) {
                            Some([only]) => Some(by_path[only].clone()),
                            _ => None,
                        });
                    if let Some(referenced) = referenced {
                        relationships.push(projections_extractor_sdk::relationship(REFERENCES_PROJECT, &id, &referenced));
                    }
                }
                for library in &target.libraries {
                    let from = &packages[&library.name.to_lowercase()];
                    for dependency in &library.dependencies {
                        let to = &packages[&dependency.to_lowercase()];
                        relationships.push(projections_extractor_sdk::relationship(DEPENDS_ON, from, to));
                    }
                }
                for dependency in &target.direct {
                    let to = &packages[&dependency.to_lowercase()];
                    relationships.push(projections_extractor_sdk::relationship(DIRECT_DEPENDENCY, &framework_id, to));
                }
                // A framework's project references are direct dependencies too: its dependency group names them
                // (`Domain >= 1.0.0`) beside its package references.
                relationships.extend(
                    target
                        .declared
                        .iter()
                        .map(|name| name.to_lowercase())
                        .filter(|name| project_references.contains(name))
                        .map(|name| projections_extractor_sdk::relationship(DIRECT_DEPENDENCY, &framework_id, &packages[&name])),
                );
            }
        }
        self.entities.extend(entities);
        self.relationships.extend(relationships);
        Ok(())
    }
}

/// An entity as the built-in draws it: what the restore resolved.
pub(crate) fn entity(id: &str, kind: &str, label: &str, data: serde_json::Value) -> serde_json::Value {
    json!({"id": id, "kind": kind, "label": label, "data": data, "confidence": crate::constants::AUTHORITATIVE})
}
