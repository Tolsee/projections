//! `pdm.lock`, lock versions 4.x: every locked package and its dependencies.
//! PDM locks an extra as its own entry (`name`, `version` and `extras`) whose
//! dependencies are the extra's and the package itself; those become the
//! package's extras. The project isn't locked: what it declares comes from
//! `pyproject.toml`.

use super::toml;
use crate::model::{Dependency, Locked, Lockfile};
use crate::requirement::{self, normalize};
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn parse(path: &str, text: &str) -> Result<Lockfile> {
    let document = toml(text, path)?;
    let version = &document["metadata"]["lock_version"];
    ensure!(
        version.as_str().is_some_and(|v| v.starts_with("4.")),
        "{path}: unsupported pdm.lock lock_version {version}; expected 4.x"
    );
    let mut lockfile = Lockfile {
        path: path.to_owned(),
        version: Some(version.clone()),
        ..Lockfile::default()
    };
    // (name, version) to package index; extras entries wait for their package.
    let mut index: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut variants = vec![];
    for package in document["package"].as_array().into_iter().flatten() {
        let label = package["name"].as_str().with_context(|| format!("{path}: a package has no name"))?;
        let version = package["version"].as_str().unwrap_or_default();
        let name = normalize(label);
        let dependencies: Vec<Dependency> = super::strings(&package["dependencies"])
            .iter()
            .filter_map(|text| requirement::parse(text))
            .map(|r| Dependency {
                name: r.name,
                version: None,
                specifier: r.specifier.or(r.url),
                extras: r.extras,
                marker: r.marker,
                source: None,
            })
            .collect();
        let extras = super::strings(&package["extras"]);
        if !extras.is_empty() {
            variants.push((name, version.to_owned(), label.to_owned(), extras, dependencies));
            continue;
        }
        index.insert((name.clone(), version.to_owned()), lockfile.packages.len());
        lockfile.packages.push(Locked {
            name,
            label: label.to_owned(),
            version: version.to_owned(),
            source: source(package),
            dependencies,
            extras: BTreeMap::new(),
        });
    }
    for (name, version, label, extras, dependencies) in variants {
        let at = *index.entry((name.clone(), version.clone())).or_insert_with(|| {
            lockfile.packages.push(Locked {
                name: name.clone(),
                label,
                version,
                ..Locked::default()
            });
            lockfile.packages.len() - 1
        });
        // The extra's own entry depends on the package itself, which is no dependency.
        let added: Vec<Dependency> = dependencies.into_iter().filter(|d| d.name != name).collect();
        for extra in extras {
            lockfile.packages[at].extras.insert(normalize(&extra), added.clone());
        }
    }
    Ok(lockfile)
}

/// Where a package comes from, when not a registry: `git+<url>@<commit>`, a URL, or `path <path>`. The locked commit is
/// part of it, so moving a Git dependency to another commit is a change.
fn source(package: &Value) -> Option<String> {
    let text = |key: &str| package[key].as_str();
    text("git")
        .map(|url| match text("revision") {
            Some(revision) => format!("git+{url}@{revision}"),
            None => format!("git+{url}"),
        })
        .or_else(|| text("url").map(str::to_owned))
        .or_else(|| text("path").map(|path| format!("path {path}")))
}
