//! The entities of locked packages and projects, and where a path dependency points.

use crate::Project;
use crate::read::Locked;
use projections_extractor_sdk::key;
use serde_json::{Value, json};

/// A locked package's entity: its version, source, Git commit and how it was asked for, Hex package and managers.
pub(crate) fn locked_entity(package: &Locked, evidence: Value) -> Value {
    let mut data = json!({});
    if let Some(version) = &package.version {
        data["version"] = json!(version);
    }
    if let Some(source) = &package.source {
        data["source"] = json!(source);
    }
    if let Some(revision) = &package.revision {
        data["revision"] = json!(revision);
    }
    for (option, value) in &package.git {
        data[option] = json!(value);
    }
    if let Some(name) = &package.package {
        data["package"] = json!(name);
    }
    if !matches!(package.scm.as_str(), "hex" | "git") {
        data["scm"] = json!(package.scm);
    }
    if !package.managers.is_empty() {
        data["managers"] = json!(package.managers);
    }
    json!({"id": key(&["package", &package.name]), "kind": "package", "label": package.name, "data": data, "confidence": "authoritative", "evidence": evidence})
}

pub(crate) fn project_entity(project: &Project) -> Value {
    let mut data = json!({"path": project.directory});
    if let Some(version) = &project.version {
        data["version"] = json!(version);
    }
    let mut entity = json!({"id": project.id, "kind": "project", "label": project.label, "data": data, "confidence": "authoritative"});
    if let Some(manifest) = &project.manifest {
        entity["evidence"] = json!([{"kind": "manifest", "source": manifest}]);
    }
    entity
}

/// The directory relative to the root that a path dependency of the project in `directory` names, when it's inside.
pub fn local(directory: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = directory.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(if parts.is_empty() { ".".to_owned() } else { parts.join("/") })
}
