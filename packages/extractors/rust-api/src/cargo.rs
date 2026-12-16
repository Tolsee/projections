//! Running Cargo: `cargo rustdoc` for the documented crate, then `cargo
//! metadata` and `cargo rustdoc` again for each crate its glob re-exports read
//! from, and each workspace crate its named re-exports do.

use crate::{MAX_RUSTDOC_BYTES, model};
use anyhow::{Context as _, Result};
use model::Dependency;
use projections_extractor_sdk::{Context, execute, parse_json, read_file};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

/// The most other crates documented to expand re-exports of them, which can
/// chain from crate to crate.
const MAX_DEPENDENCIES: usize = 8;

const NOT_A_DEPENDENCY: &str = "it is not a Cargo dependency";

/// How each `cargo` command of an extraction runs: the same Cargo, manifest,
/// toolchain, feature selection and target directory.
pub(crate) struct Cargo<'a> {
    pub(crate) cx: &'a Context,
    pub(crate) root: &'a Path,
    pub(crate) program: String,
    pub(crate) manifest: String,
    pub(crate) package: Option<String>,
    pub(crate) features: Vec<String>,
    pub(crate) switches: Vec<String>,
    pub(crate) target: PathBuf,
    pub(crate) overrides: BTreeMap<String, String>,
}

impl Cargo<'_> {
    pub(crate) fn run(&self, argv: Vec<String>) -> Result<String> {
        execute(self.cx, self.root, argv, None, self.overrides.clone(), true)
    }

    /// `cargo rustdoc` for `package`'s library, with `selection`'s feature flags.
    pub(crate) fn rustdoc(&self, package: Option<&str>, selection: Vec<String>) -> Result<String> {
        let mut argv = vec![
            self.program.clone(),
            "rustdoc".into(),
            "--lib".into(),
            "--manifest-path".into(),
            self.manifest.clone(),
            "--target-dir".into(),
            self.target.to_string_lossy().into_owned(),
        ];
        if let Some(package) = package {
            argv.extend(["--package".into(), package.to_owned()]);
        }
        argv.extend(selection);
        argv.extend([
            "--".into(),
            "-Z".into(),
            "unstable-options".into(),
            "--output-format".into(),
            "json".into(),
        ]);
        self.run(argv)
    }

    /// The documented package's feature flags; `qualified` names its features
    /// `package/feature`, as a command that selects no package needs them.
    pub(crate) fn selection(&self, qualified: bool) -> Vec<String> {
        let mut flags = self.switches.clone();
        if !self.features.is_empty() {
            let features: Vec<String> = match (&self.package, qualified) {
                (Some(package), true) => self
                    .features
                    .iter()
                    .map(|feature| {
                        if feature.contains('/') {
                            feature.clone()
                        } else {
                            format!("{package}/{feature}")
                        }
                    })
                    .collect(),
                _ => self.features.clone(),
            };
            flags.extend(["--features".into(), features.join(",")]);
        }
        flags
    }
}

pub(crate) fn read_rustdoc(document: &Path) -> Result<Value> {
    let bytes = read_file(document, MAX_RUSTDOC_BYTES)?;
    let text = String::from_utf8(bytes).context("rustdoc JSON is not UTF-8")?;
    parse_json(&text).context("rustdoc wrote invalid JSON")
}

/// The rustdoc JSON of each crate the document's glob re-exports read from,
/// and of each crate of the workspace its named re-exports do, and so on for
/// theirs, found with `cargo metadata`; the crates that can't be documented are
/// limitations. `workspace` is the workspace's `cargo metadata --no-deps`:
/// only a named re-export of one of its members' libraries needs the
/// dependency graph.
pub(crate) fn dependencies(cargo: &Cargo, document: &Value, workspace: &Value) -> Result<(Vec<Dependency>, BTreeSet<String>)> {
    let (mut dependencies, mut limitations) = (Vec::<Dependency>::new(), BTreeSet::new());
    let libraries: BTreeSet<String> = workspace["packages"].as_array().into_iter().flatten().filter_map(library).collect();
    let wanted = |document: &Value| {
        let globbed = model::glob_crates(document);
        let named: BTreeSet<String> = model::named_crates(document)
            .into_iter()
            .filter(|name| libraries.contains(name) && !globbed.contains(name))
            .collect();
        globbed
            .into_iter()
            .map(|name| (name, true))
            .chain(named.into_iter().map(|name| (name, false)))
            .collect::<Vec<_>>()
    };
    let first = wanted(document);
    if first.is_empty() {
        return Ok((dependencies, limitations));
    }
    let mut argv = vec![
        cargo.program.clone(),
        "metadata".into(),
        "--format-version".into(),
        "1".into(),
        "--manifest-path".into(),
        cargo.manifest.clone(),
    ];
    argv.extend(cargo.selection(true));
    let Some(metadata) = cargo.run(argv).ok().and_then(|stdout| parse_json(&stdout).ok()) else {
        for (name, _) in first {
            limitations.insert(format!("crate `{name}` was not documented: `cargo metadata` failed"));
        }
        return Ok((dependencies, limitations));
    };
    let packages = metadata["packages"].as_array().map(Vec::as_slice).unwrap_or_default();
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let root = documented(cargo, &metadata, packages, &members, document);
    // The documents to read: which document names which crate, that document's package, and
    // whether by a glob re-export; a named one only reads a workspace member's.
    let mut queue: VecDeque<(usize, Option<&str>, String, bool)> = first.into_iter().map(|(name, glob)| (0, root, name, glob)).collect();
    let (mut seen, mut loaded) = (BTreeSet::new(), BTreeMap::<&str, usize>::new());
    // rustdoc names the crate that defines an item, which a re-export can reach through another crate.
    let resolve = |package: Option<&str>, name: &str| match package {
        Some(package) => dependency(&metadata, packages, package, name).or_else(|reason| match reason {
            NOT_A_DEPENDENCY => reachable(&metadata, packages, package, name),
            _ => Err(reason),
        }),
        None => Err("the documented package isn't in `cargo metadata`"),
    };
    // Named re-exports of crates that aren't documented for them (registry crates), which expand
    // if a glob re-export documents the crate anyway.
    let unqueued = |document: &Value| {
        let queued: BTreeSet<String> = wanted(document).into_iter().map(|(name, _)| name).collect();
        model::named_crates(document)
            .into_iter()
            .filter(|name| !queued.contains(name))
            .collect::<Vec<_>>()
    };
    let mut deferred: Vec<(usize, Option<&str>, String)> = unqueued(document).into_iter().map(|name| (0, root, name)).collect();
    while let Some((from, package, name, glob)) = queue.pop_front() {
        if !seen.insert((from, name.clone())) {
            continue;
        }
        let requested = package;
        let package = match resolve(package, &name) {
            Ok(package) => package,
            Err(reason) => {
                limitations.insert(format!("crate `{name}` was not documented: {reason}"));
                continue;
            }
        };
        let id = package["id"].as_str().unwrap_or_default();
        // A registry crate's named re-exports stay `re-export` entities, unless a glob documents it.
        if !glob && !members.contains(id) {
            deferred.push((from, requested, name));
            continue;
        }
        if let Some(&document) = loaded.get(id) {
            dependencies[document - 1].names.push((from, name));
            continue;
        }
        if dependencies.len() == MAX_DEPENDENCIES {
            limitations.insert(format!(
                "crate `{name}` was not documented: at most {MAX_DEPENDENCIES} crates are documented to expand re-exports"
            ));
            continue;
        }
        let spec = format!(
            "{}@{}",
            package["name"].as_str().unwrap_or_default(),
            package["version"].as_str().unwrap_or_default()
        );
        // A workspace member documented alone has only its own default features; anything else
        // has the ones the workspace's build unifies, and Cargo refuses features for it.
        let selection = if members.contains(id) {
            let features: Vec<&str> = metadata["resolve"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|node| node["id"] == id)
                .and_then(|node| node["features"].as_array())
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let mut selection = vec!["--no-default-features".to_owned()];
            if !features.is_empty() {
                selection.extend(["--features".to_owned(), features.join(",")]);
            }
            selection
        } else {
            Vec::new()
        };
        let file = cargo.target.join("doc").join(format!("{name}.json"));
        match cargo.rustdoc(Some(&spec), selection).and_then(|_| read_rustdoc(&file)) {
            Ok(document) => {
                let number = dependencies.len() + 1;
                loaded.insert(id, number);
                queue.extend(wanted(&document).into_iter().map(|(next, glob)| (number, Some(id), next, glob)));
                deferred.extend(unqueued(&document).into_iter().map(|next| (number, Some(id), next)));
                dependencies.push(Dependency {
                    document,
                    names: vec![(from, name)],
                });
            }
            Err(_) => {
                limitations.insert(format!("crate `{name}` was not documented: `cargo rustdoc` failed for `{spec}`"));
            }
        }
    }
    for (from, package, name) in deferred {
        if let Ok(package) = resolve(package, &name)
            && let Some(&document) = package["id"].as_str().and_then(|id| loaded.get(id))
            && !dependencies[document - 1].names.contains(&(from, name.clone()))
        {
            dependencies[document - 1].names.push((from, name));
        }
    }
    Ok((dependencies, limitations))
}

/// The documented package's ID: `inputs.package`, the manifest's package, or
/// else (a virtual manifest's default member) the workspace member whose
/// library is the documented crate.
fn documented<'m>(
    cargo: &Cargo,
    metadata: &'m Value,
    packages: &'m [Value],
    members: &BTreeSet<&str>,
    document: &Value,
) -> Option<&'m str> {
    let member = |package: &&Value| package["id"].as_str().is_some_and(|id| members.contains(id));
    if let Some(name) = &cargo.package {
        return packages
            .iter()
            .filter(member)
            .find(|package| package["name"] == name.as_str())
            .and_then(|package| package["id"].as_str());
    }
    if let Some(root) = metadata["resolve"]["root"].as_str() {
        return Some(root);
    }
    let crate_name = model::crate_name(document)?;
    let mut candidates = packages.iter().filter(member).filter(|package| {
        library(package).as_deref() == Some(crate_name)
            && document["crate_version"]
                .as_str()
                .is_none_or(|version| package["version"] == version)
    });
    match (candidates.next(), candidates.next()) {
        (Some(package), None) => package["id"].as_str(),
        _ => None,
    }
}

/// The package that is crate `name` among package `from`'s normal dependencies.
/// Two (such as two versions, each renamed) can't be told apart by name.
fn dependency<'m>(metadata: &Value, packages: &'m [Value], from: &str, name: &str) -> Result<&'m Value, &'static str> {
    let node = metadata["resolve"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|node| node["id"] == from);
    let mut found: Vec<&Value> = node
        .and_then(|node| node["deps"].as_array())
        .into_iter()
        .flatten()
        .filter(|dependency| normal(dependency))
        .filter_map(|dependency| dependency["pkg"].as_str())
        .filter_map(|id| packages.iter().find(|package| package["id"] == id))
        .filter(|package| library(package).as_deref() == Some(name))
        .collect();
    found.dedup_by_key(|package| package["id"].as_str());
    match found.as_slice() {
        [package] => Ok(package),
        [] => Err(NOT_A_DEPENDENCY),
        _ => Err("more than one dependency has a crate of that name"),
    }
}

/// The package that is crate `name` among those package `from` depends on
/// through other packages' normal dependencies, as for `pub use middle::Item`
/// of an item `middle` re-exports from a third crate. Two (such as two
/// versions) can't be told apart by name.
fn reachable<'m>(metadata: &Value, packages: &'m [Value], from: &str, name: &str) -> Result<&'m Value, &'static str> {
    let nodes: BTreeMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| Some((node["id"].as_str()?, node)))
        .collect();
    let (mut queue, mut seen, mut found) = (VecDeque::from([from]), BTreeSet::from([from]), Vec::new());
    while let Some(id) = queue.pop_front() {
        let deps = nodes.get(id).and_then(|node| node["deps"].as_array()).into_iter().flatten();
        for package in deps
            .filter(|dependency| normal(dependency))
            .filter_map(|dependency| dependency["pkg"].as_str())
        {
            if !seen.insert(package) {
                continue;
            }
            queue.push_back(package);
            if let Some(found_package) = packages.iter().find(|candidate| candidate["id"] == package)
                && library(found_package).as_deref() == Some(name)
            {
                found.push(found_package);
            }
        }
    }
    match found.as_slice() {
        [package] => Ok(package),
        [] => Err(NOT_A_DEPENDENCY),
        _ => Err("more than one dependency has a crate of that name"),
    }
}

/// Whether a `cargo metadata` dependency edge is a normal dependency, which a
/// library's API can use; a dev- or build-dependency isn't. Without
/// `dep_kinds`, it is.
fn normal(dependency: &Value) -> bool {
    dependency["dep_kinds"]
        .as_array()
        .is_none_or(|kinds| kinds.iter().any(|kind| kind["kind"].is_null()))
}

/// A package's library crate name.
fn library(package: &Value) -> Option<String> {
    package["targets"]
        .as_array()?
        .iter()
        .find(|target| {
            target["kind"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|kind| ["lib", "rlib", "dylib", "proc-macro"].contains(&kind.as_str().unwrap_or_default()))
        })
        .and_then(|target| target["name"].as_str())
        .map(|name| name.replace('-', "_"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_crate_reached_through_another_dependency_is_found_and_two_are_not_told_apart() {
        let package = |id: &str, name: &str| json!({"id": id, "name": name, "targets": [{"name": name, "kind": ["lib"]}]});
        let normal = |pkg: &str| json!({"pkg": pkg, "dep_kinds": [{"kind": null}]});
        // `pub use middle::S`, of an `S` that `core` defines: rustdoc names `core`, which `facade` doesn't depend on.
        let mut metadata = json!({
            "packages": [package("facade", "facade"), package("middle", "middle"), package("core@1", "core"), package("core@2", "core")],
            "resolve": {"nodes": [
                // A dev-dependency on another version can't be what the library re-exports.
                {"id": "facade", "deps": [normal("middle"), {"pkg": "core@2", "dep_kinds": [{"kind": "dev"}]}]},
                {"id": "middle", "deps": [normal("core@1"), {"pkg": "core@2", "dep_kinds": [{"kind": "dev"}]}]}
            ]}
        });
        let packages = metadata["packages"].as_array().unwrap().clone();
        assert_eq!(dependency(&metadata, &packages, "facade", "core").unwrap_err(), NOT_A_DEPENDENCY);
        // A dev-dependency isn't part of `middle`'s library.
        assert_eq!(reachable(&metadata, &packages, "facade", "core").unwrap()["id"], "core@1");
        metadata["resolve"]["nodes"][1]["deps"][1] = normal("core@2");
        assert_eq!(
            reachable(&metadata, &packages, "facade", "core").unwrap_err(),
            "more than one dependency has a crate of that name"
        );
    }

    #[test]
    fn two_dependencies_with_one_crate_name_are_not_told_apart() {
        let package = |id: &str| json!({"id": id, "name": "facade-inner", "targets": [{"name": "facade_inner", "kind": ["lib"]}]});
        let metadata = json!({
            "packages": [package("inner@1"), package("inner@2")],
            "resolve": {"nodes": [{"id": "facade", "deps": [{"name": "inner1", "pkg": "inner@1"}, {"name": "inner2", "pkg": "inner@2"}]}]}
        });
        let packages = metadata["packages"].as_array().unwrap();
        assert_eq!(
            dependency(&metadata, packages, "facade", "facade_inner").unwrap_err(),
            "more than one dependency has a crate of that name"
        );
        assert_eq!(
            dependency(&metadata, &packages[..1], "facade", "facade_inner").unwrap()["id"],
            "inner@1"
        );
    }
}
