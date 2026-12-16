//! `bun.lock`, Bun's text lockfile (Bun 1.2 and newer write it by default):
//! JSON with trailing commas. `packages` is keyed by where Bun installs each
//! package: its name (`react`), or under the package or workspace that needs
//! another version (`pkg-a/react`, `@types/node-fetch/@types/node`). Each
//! entry is `["<name>@<resolution>", …, {dependencies, …}?, …]`.

use super::{Builder, Entries, LOCKED_KINDS, Lockfile, Origin, Target, split_name};
use crate::registries::Registries;
use crate::source::{Hash, Kind, Source, classify, origin};
use anyhow::{Context, Result, bail, ensure};
use projections_extractor_sdk::parse_json;
use serde_json::Value;
use std::collections::BTreeMap;

/// What a `packages` key installs.
#[derive(Clone, Debug)]
pub(super) enum Installed {
    Package(usize),
    /// A workspace package, by directory.
    Workspace(String),
}

/// JSON without the trailing commas (and comments) Bun's text lockfile may hold.
pub(super) fn strict_json(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    // The index of the next byte that isn't whitespace or in a comment, from `index`.
    let significant = |mut index: usize| {
        loop {
            match bytes.get(index) {
                Some(b' ' | b'\t' | b'\r' | b'\n') => index += 1,
                Some(b'/') if bytes.get(index + 1) == Some(&b'/') => {
                    index = bytes[index..]
                        .iter()
                        .position(|byte| *byte == b'\n')
                        .map_or(bytes.len(), |end| index + end);
                }
                Some(b'/') if bytes.get(index + 1) == Some(&b'*') => {
                    index = bytes[index + 2..]
                        .windows(2)
                        .position(|pair| pair == b"*/")
                        .map_or(bytes.len(), |end| index + 2 + end + 2);
                }
                _ => return index,
            }
        }
    };
    while index < bytes.len() {
        match bytes[index] {
            b'"' => {
                let start = index;
                index += 1;
                while index < bytes.len() && bytes[index] != b'"' {
                    index += if bytes[index] == b'\\' { 2 } else { 1 };
                }
                index = (index + 1).min(bytes.len());
                out.extend_from_slice(&bytes[start..index]);
            }
            b'/' if matches!(bytes.get(index + 1), Some(b'/' | b'*')) => index = significant(index),
            // A comma whose next significant byte closes the object or array is dropped.
            b',' if matches!(bytes.get(significant(index + 1)), Some(b'}' | b']')) => index += 1,
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// A `packages` key's segments, one per package name (a scoped name is one segment).
pub(super) fn segments(key: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut scope: Option<&str> = None;
    for part in key.split('/') {
        match scope.take() {
            Some(scope) => found.push(format!("{scope}/{part}")),
            None if part.starts_with('@') => scope = Some(part),
            None => found.push(part.to_owned()),
        }
    }
    found.extend(scope.map(str::to_owned));
    found
}

/// Bun's lookup: the dependency `key` of the package installed at `from` (a
/// `packages` key, or a workspace's name) is the nearest `<from>/<key>`,
/// walking up `from`'s segments to the top-level `<key>`.
pub(super) fn bun_target(packages: &BTreeMap<String, Installed>, from: &str, key: &str) -> Option<Target> {
    let mut scope = if from.is_empty() { vec![] } else { segments(from) };
    loop {
        let candidate = if scope.is_empty() {
            key.to_owned()
        } else {
            format!("{}/{key}", scope.join("/"))
        };
        if let Some(installed) = packages.get(&candidate) {
            return Some(match installed {
                Installed::Package(index) => Target::Package(*index),
                Installed::Workspace(directory) => Target::Workspace(directory.clone()),
            });
        }
        scope.pop()?;
    }
}

/// The newest `lockfileVersion` read. Bun's versions so far: 1 stopped listing a
/// workspace package's dependencies in its `packages` entry (which isn't read
/// either way), 2 only made Bun's own parsing stricter, and 3 lets `overrides`
/// values be objects of scoped rules. None changed how `packages` records what
/// was installed, which is what resolution reads.
const NEWEST_VERSION: u64 = 3;

/// Why `version` isn't read, when it is newer than [`NEWEST_VERSION`].
pub(super) fn unsupported(version: u64) -> Option<String> {
    (version > NEWEST_VERSION).then(|| {
        format!(
            "lockfileVersion {version} is newer than this extractor reads (bun.lock versions 0 to {NEWEST_VERSION}). Upgrade Projections; if the newest release still can't read it, report it at https://github.com/githubnext/projections/issues with the Bun version that wrote it"
        )
    })
}

/// The lockfile's `lockfileVersion`.
pub(super) fn version(lock: &Value) -> Result<u64> {
    lock["lockfileVersion"].as_u64().context("lockfileVersion must be a number")
}

/// Checks `overrides`: each value is a version (`"is-odd": "0.1.2"`) or, from
/// lockfile version 3, an object of scoped rules keyed by the package they
/// apply under (`"is-even": {"is-odd": "0.1.2"}`, `"is-number@^6": {".": "6.0.0"}`).
/// Bun reads both shapes at every version. They aren't needed to resolve:
/// `packages` records what each override installed, where it installed it.
fn check_overrides(lock: &Value) -> Result<()> {
    let Some(overrides) = lock.get("overrides") else {
        return Ok(());
    };
    let overrides = overrides.as_object().context("overrides must be an object")?;
    for (key, value) in overrides {
        let versions = match value {
            Value::String(_) => continue,
            Value::Object(rules) => rules.values().all(Value::is_string),
            _ => false,
        };
        ensure!(
            versions,
            "overrides[{key:?}] must be a version or an object of versions, as Bun writes it"
        );
    }
    Ok(())
}

/// Where a Bun package came from: the resolution in its first element when that names a source (`github:…`, a Git or
/// tarball URL, `file:`, `link:`); otherwise it is a registry's version, from the registry its second element names,
/// or, when that is empty, the registry configured for `name`. Its integrity is the hash a registry package's entry
/// ends with.
fn bun_origin(entry: &Value, name: &str, resolution: &str, registries: &Registries) -> Origin {
    let source = classify(resolution, |host| registries.is_registry(host)).or_else(|| {
        let registry = entry[1].as_str()?;
        let host = if registry.is_empty() {
            registries.host(name)
        } else {
            origin(registry)
        };
        Some(Source::new(Kind::Registry, host))
    });
    let integrity = entry.as_array().and_then(|items| items.last()?.as_str()).and_then(Hash::sri);
    Origin { source, integrity }
}

pub(super) fn bun(text: &str, registries: &Registries) -> Result<Lockfile> {
    let lock = parse_json(&strict_json(text))?;
    let version = version(&lock)?;
    if let Some(problem) = unsupported(version) {
        bail!(problem);
    }
    check_overrides(&lock)?;
    let workspaces: BTreeMap<String, String> = lock["workspaces"]
        .as_object()
        .context("workspaces must be an object")?
        .iter()
        .filter_map(|(directory, workspace)| Some((directory.clone(), workspace["name"].as_str()?.to_owned())))
        .collect();
    let entries = lock["packages"].as_object().context("packages must be an object")?;
    let mut builder = Builder::default();
    let mut packages = BTreeMap::new();
    let mut infos = Vec::new();
    for (key, entry) in entries {
        let ident = entry[0]
            .as_str()
            .with_context(|| format!("packages[{key:?}] must start with name@resolution"))?;
        let (name, resolution) = split_name(ident).with_context(|| format!("packages[{key:?}]: {ident:?} names no resolution"))?;
        if let Some(directory) = resolution.strip_prefix("workspace:") {
            packages.insert(key.clone(), Installed::Workspace(directory.to_owned()));
            continue;
        }
        let package = builder.add(name, resolution, bun_origin(entry, name, resolution, registries));
        packages.insert(key.clone(), Installed::Package(package));
        if let Some(info) = entry.as_array().into_iter().flatten().skip(1).find(|item| item.is_object()) {
            infos.push((package, info));
        }
    }
    for (package, info) in infos {
        for kind in LOCKED_KINDS {
            if let Some(map) = info[kind].as_object() {
                for (key, range) in map {
                    builder.depend(package, kind, key, range.as_str());
                }
            }
        }
    }
    // A package's dependencies resolve from the first place it was installed.
    let mut first_key: BTreeMap<usize, String> = BTreeMap::new();
    for (key, installed) in &packages {
        if let Installed::Package(package) = installed {
            first_key.entry(*package).or_insert_with(|| key.clone());
        }
    }
    let (installed, position) = builder.finish(|package, key, _| bun_target(&packages, &first_key[&package], key));
    let packages = packages
        .into_iter()
        .map(|(key, installed)| {
            let installed = match installed {
                Installed::Package(package) => Installed::Package(position[package]),
                workspace => workspace,
            };
            (key, installed)
        })
        .collect();
    Ok(Lockfile {
        version: version.to_string(),
        packages: installed,
        entries: Entries::Bun { packages, workspaces },
    })
}

/// A workspace package's dependency: `<workspace name>/<key>` when Bun installed another version for it, else `<key>`.
pub(super) fn bun_workspace_target(
    packages: &BTreeMap<String, Installed>,
    workspaces: &BTreeMap<String, String>,
    directory: &str,
    key: &str,
) -> Option<Target> {
    let from = if directory.is_empty() {
        ""
    } else {
        workspaces.get(directory).map_or("", String::as_str)
    };
    bun_target(packages, from, key)
}
