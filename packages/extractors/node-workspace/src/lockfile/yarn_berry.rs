//! Yarn Berry `yarn.lock` (with `__metadata`).

use super::{Builder, Entries, LOCKED_KINDS, Lockfile, Origin, Resolved, Target, split_name, version_text, yaml};
use crate::registries::Registries;
use crate::source::{Hash, Kind, Source, classify};
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

/// A Berry descriptor for `key` and `range`: `npm:` is added to ranges without a
/// protocol, as Berry does.
pub(super) fn berry_descriptor(key: &str, range: &str) -> String {
    let has_protocol = range.split_once(':').is_some_and(|(protocol, _)| {
        !protocol.is_empty()
            && protocol.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
            && protocol.starts_with(|c: char| c.is_ascii_alphabetic())
    });
    if has_protocol {
        format!("{key}@{range}")
    } else {
        format!("{key}@npm:{range}")
    }
}

pub(super) fn berry_target(descriptors: &BTreeMap<String, Resolved>, key: &str, range: &str) -> Option<Target> {
    descriptors.get(&berry_descriptor(key, range)).map(|resolved| match resolved {
        Resolved::Package(package) => Target::Package(*package),
        Resolved::Workspace(directory) => Target::Workspace(directory.clone()),
    })
}

/// Where a Berry package came from, by the reference in its resolution after the name: `npm:<version>` from the
/// registry configured for `name`, a Git repository (`…#commit=…`, a `.git` URL or a shorthand), a tarball URL,
/// `file:`, `link:` or `portal:`. A `patch:` is the source of the package it patches.
fn source(reference: &str, name: &str, registries: &Registries) -> Option<Source> {
    if reference.starts_with("npm:") {
        return Some(Source::new(Kind::Registry, registries.host(name)));
    }
    if let Some(patched) = reference.strip_prefix("patch:") {
        let locator = patched.split('#').next().unwrap_or(patched).replace("%3A", ":").replace("%40", "@");
        let (name, reference) = split_name(&locator)?;
        return source(reference, name, registries);
    }
    let url = reference.split('#').next().unwrap_or(reference);
    if reference.contains("#commit=") || url.ends_with(".git") {
        return Some(Source::new(Kind::Git, classify(url, |_| false).and_then(|source| source.host)));
    }
    classify(reference, |host| registries.is_registry(host))
}

/// A Berry checksum (`10c0/<hex>`, or `<hex>` with the lockfile's `cacheKey`): its algorithm is Yarn's cache key, which
/// changes every checksum when Yarn changes how it builds its cache, so checksums are compared only under one key.
fn integrity(checksum: &str, cache_key: Option<&str>) -> Option<Hash> {
    let (key, value) = match checksum.split_once('/') {
        Some((key, value)) => (key, value),
        None => (cache_key?, checksum),
    };
    (!value.is_empty()).then(|| Hash::new(&format!("yarn-cache-{key}"), value))
}

pub(super) fn yarn_berry(text: &str, registries: &Registries) -> Result<Lockfile> {
    let lock = yaml(text, "yarn.lock")?;
    let lock = lock.as_object().context("yarn.lock must be a mapping")?;
    let version = lock
        .get("__metadata")
        .and_then(|m| version_text(&m["version"]))
        .context("__metadata.version is missing")?;
    let cache_key = lock.get("__metadata").and_then(|m| version_text(&m["cacheKey"]));
    let mut builder = Builder::default();
    let mut descriptors = BTreeMap::new();
    for (key, entry) in lock {
        if key == "__metadata" {
            continue;
        }
        let resolution = entry["resolution"].as_str().with_context(|| format!("{key} has no resolution"))?;
        let resolved = match resolution.split_once("@workspace:") {
            Some((_, directory)) => Resolved::Workspace(if directory == "." { "" } else { directory }.to_owned()),
            None => {
                let version = version_text(&entry["version"]).with_context(|| format!("{key} has no version"))?;
                let (name, reference) = split_name(resolution).with_context(|| format!("{key} has an unrecognized resolution"))?;
                let origin = Origin {
                    source: source(reference, name, registries),
                    integrity: entry["checksum"]
                        .as_str()
                        .and_then(|checksum| integrity(checksum, cache_key.as_deref())),
                };
                let package = builder.add(name, &version, origin);
                if let Some(dependencies) = entry["dependencies"].as_object() {
                    for (dependency, range) in dependencies {
                        // Berry records optional dependencies with the others and marks them.
                        let optional = entry["dependenciesMeta"][dependency]["optional"] == true;
                        let kind = LOCKED_KINDS[usize::from(optional)];
                        if let Some(range) = version_text(range) {
                            builder.depend(package, kind, dependency, Some(&range));
                        }
                    }
                }
                Resolved::Package(package)
            }
        };
        for descriptor in key.split(", ") {
            if descriptors.insert(descriptor.trim().to_owned(), resolved.clone()).is_some() {
                bail!("Duplicate descriptor {descriptor}");
            }
        }
    }
    let (installed, position) = builder.finish(|_, key, range| berry_target(&descriptors, key, range?));
    let descriptors = descriptors
        .into_iter()
        .map(|(descriptor, resolved)| {
            let resolved = match resolved {
                Resolved::Package(package) => Resolved::Package(position[package]),
                other => other,
            };
            (descriptor, resolved)
        })
        .collect();
    Ok(Lockfile {
        version,
        packages: installed,
        entries: Entries::YarnBerry(descriptors),
    })
}
