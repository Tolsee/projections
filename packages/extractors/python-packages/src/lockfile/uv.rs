//! `uv.lock`, version 1: every package of the workspace's universal
//! resolution, the dependencies, extras and dependency groups uv resolved for
//! each, and the requirements the workspace members declared.

use super::toml;
use crate::model::{DEPENDENCIES, DEV, Declaration, Dependency, Locked, Lockfile, OPTIONAL};
use crate::requirement::{marker_extra, normalize};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};

/// Sources of packages that are part of the workspace or the checkout rather than installed from elsewhere.
const LOCAL: [&str; 4] = ["editable", "virtual", "directory", "path"];

pub fn parse(path: &str, text: &str) -> Result<Lockfile> {
    let document = toml(text, path)?;
    ensure!(
        document["version"] == 1,
        "{path}: unsupported uv.lock version {}; expected version 1",
        document["version"]
    );
    let evidence = json!([{"kind":"lockfile","source":path}]);
    let mut lockfile = Lockfile {
        path: path.to_owned(),
        version: Some(document["version"].clone()),
        ..Lockfile::default()
    };
    for package in document["package"].as_array().into_iter().flatten() {
        let label = package["name"].as_str().with_context(|| format!("{path}: a package has no name"))?;
        let name = normalize(label);
        let (source, local) = source(&package["source"]);
        let dependencies = dependencies(&package["dependencies"], path)?;
        let extras = groups(&package["optional-dependencies"], path)?;
        if local {
            let metadata = &package["metadata"];
            let mut declarations = vec![];
            let mut declare = |kind, group: Option<&String>, dependency: Dependency, declared: Option<&Value>| {
                let mut dependency = dependency;
                dependency.specifier = declared.and_then(|d| d["specifier"].as_str()).map(str::to_owned);
                declarations.push(Declaration {
                    kind,
                    group: group.cloned(),
                    file: None,
                    dependency,
                    pinned: None,
                    evidence: evidence.clone(),
                });
            };
            for dependency in &dependencies {
                let declared = requirement(&metadata["requires-dist"], dependency, |marker| marker_extra(marker).is_none());
                declare(DEPENDENCIES, None, dependency.clone(), declared);
            }
            for (extra, list) in &extras {
                for dependency in list {
                    let declared = requirement(&metadata["requires-dist"], dependency, |marker| {
                        marker_extra(marker).as_ref() == Some(extra)
                    });
                    declare(OPTIONAL, Some(extra), dependency.clone(), declared);
                }
            }
            for (group, list) in groups(&package["dev-dependencies"], path)? {
                for dependency in list {
                    let declared = requirement(&metadata["requires-dev"][&group], &dependency, |_| true);
                    declare(DEV, Some(&group), dependency, declared);
                }
            }
            lockfile.projects.insert(name.clone(), declarations);
        }
        lockfile.packages.push(Locked {
            name,
            label: label.to_owned(),
            version: package["version"].as_str().unwrap_or_default().to_owned(),
            source,
            dependencies,
            extras,
        });
    }
    // A virtual workspace root, which has no package of its own, records its requirements in the manifest.
    let manifest = &document["manifest"];
    let mut root = |kind, group: Option<String>, list: &Value| -> Result<()> {
        for item in list.as_array().into_iter().flatten() {
            let mut dependency = dependency(item, path)?;
            dependency.specifier = item["specifier"].as_str().map(str::to_owned);
            lockfile.root.push(Declaration {
                kind,
                group: group.clone(),
                file: None,
                dependency,
                pinned: None,
                evidence: evidence.clone(),
            });
        }
        Ok(())
    };
    root(DEPENDENCIES, None, &manifest["requirements"])?;
    for (group, list) in manifest["dependency-groups"].as_object().into_iter().flatten() {
        root(DEV, Some(normalize(group)), list)?;
    }
    Ok(lockfile)
}

/// A package's source, and whether it is local: a registry's URL, `git+<url>`,
/// a URL, or `<kind> <path>` for a local one.
fn source(source: &Value) -> (Option<String>, bool) {
    let Some(table) = source.as_object() else {
        return (None, false);
    };
    for kind in LOCAL {
        if let Some(path) = table.get(kind).and_then(Value::as_str) {
            return (Some(format!("{kind} {path}")), true);
        }
    }
    let text = |key: &str| table.get(key).and_then(Value::as_str);
    let described = text("registry")
        .map(str::to_owned)
        .or_else(|| text("git").map(|url| format!("git+{url}")))
        .or_else(|| text("url").map(str::to_owned));
    (described, false)
}

fn dependencies(list: &Value, path: &str) -> Result<Vec<Dependency>> {
    list.as_array().into_iter().flatten().map(|item| dependency(item, path)).collect()
}

/// A dependency entry: `{ name, version?, source?, extra?, marker? }`.
fn dependency(item: &Value, path: &str) -> Result<Dependency> {
    let name = item["name"].as_str().with_context(|| format!("{path}: a dependency has no name"))?;
    Ok(Dependency {
        name: normalize(name),
        version: item["version"].as_str().map(str::to_owned),
        specifier: None,
        extras: super::strings(if item["extra"].is_null() { &item["extras"] } else { &item["extra"] })
            .iter()
            .map(|extra| normalize(extra))
            .collect(),
        marker: item["marker"].as_str().map(str::to_owned),
        source: source(&item["source"]).0,
    })
}

/// `optional-dependencies` or `dev-dependencies`: each extra or group's dependencies.
fn groups(table: &Value, path: &str) -> Result<std::collections::BTreeMap<String, Vec<Dependency>>> {
    table
        .as_object()
        .into_iter()
        .flatten()
        .map(|(group, list)| Ok((normalize(group), dependencies(list, path)?)))
        .collect()
}

/// The declared requirement a locked dependency comes from, in a member's
/// `requires-dist` or a `requires-dev` group: of those for its name whose
/// marker `selects`, the one with its marker (a project can require one name
/// under several markers, each with its own specifier, and uv locks each as
/// its own dependency), else one whose marker includes it (`extra == 'cli'
/// and …`), else the first; else any for its name.
fn requirement<'a>(list: &'a Value, dependency: &Dependency, selects: impl Fn(&str) -> bool) -> Option<&'a Value> {
    let marker = |item: &Value| item["marker"].as_str().unwrap_or_default().to_owned();
    let named: Vec<&Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["name"].as_str().is_some_and(|n| normalize(n) == dependency.name))
        .collect();
    let selected: Vec<&Value> = named.iter().copied().filter(|item| selects(&marker(item))).collect();
    let locked = dependency.marker.as_deref();
    locked
        .and_then(|locked| {
            selected
                .iter()
                .find(|item| marker(item) == locked)
                .or_else(|| selected.iter().find(|item| marker(item).contains(locked)))
        })
        .or(selected.first())
        .or(named.first())
        .copied()
}
