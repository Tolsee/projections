//! The resolved package graph cargo metadata describes, typed: each package with its stable ID, what each depends on,
//! and the workspace's members.

use crate::constants::{LOCAL, METADATA_VERSION, NORMAL, PREFIX};
use anyhow::{Context as _, Result, ensure};
use projections_extractor_sdk::{array, key, object, percent, stable, strings, text};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One resolved package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    /// Its stable entity ID ([`package_ids`]).
    pub id: String,
    /// Cargo's own ID for it, an absolute one for a local package, which the extraction never shows.
    pub cargo_id: String,
    pub name: String,
    pub version: String,
    /// Where it comes from: a registry or Git source as Cargo writes it, or [`LOCAL`] for a path package.
    pub source: String,
    /// A local package's directory relative to the workspace's, `.` for the workspace's own; empty for any other.
    pub place: String,
    /// Whether it is a member of the workspace.
    pub member: bool,
}

/// One of a package's resolved dependencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    /// The stable IDs of the package that depends and of the one it depends on.
    pub from: String,
    pub to: String,
    /// The name the dependent uses for it: its own, or the alias it renames it to.
    pub name: String,
    /// How it depends on it, in a stable order.
    pub kinds: Vec<Kind>,
}

/// One way a package depends on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    /// `normal`, `dev` or `build`.
    pub kind: String,
    /// The target condition it applies under (`cfg(windows)`, a target triple), if any.
    pub target: Option<String>,
}

impl Kind {
    /// It as the built-in draws it: `{"kind", "target"}`, with a null target when it has none.
    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "target": self.target})
    }
}

/// A workspace's resolved packages and their dependencies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    /// Each package, in the metadata's order.
    pub packages: Vec<Package>,
    /// Each package's dependencies, in the metadata's order.
    pub dependencies: Vec<Dependency>,
}

/// The resolved packages and dependencies `metadata` (`cargo metadata --format-version 1` output with a populated
/// `resolve`) describes. Metadata in another format, without its resolve graph (`--no-deps`), or that names a package
/// it doesn't describe, fails.
pub fn model(metadata: &Value) -> Result<Model> {
    ensure!(
        metadata["version"] == METADATA_VERSION,
        "Unsupported Cargo metadata version; expected version 1"
    );
    let workspace = text(&metadata["workspace_root"], "workspace_root")?;
    let mut packages = vec![];
    for p in array(&metadata["packages"], "Cargo packages")? {
        let source = if p["source"].is_null() {
            LOCAL
        } else {
            text(&p["source"], "package.source")?
        };
        let place = if source == LOCAL {
            let manifest = text(&p["manifest_path"], "package.manifest_path")?;
            workspace_relative(workspace, Path::new(manifest).parent().unwrap_or(Path::new("")))
        } else {
            String::new()
        };
        packages.push(Package {
            id: String::new(),
            cargo_id: text(&p["id"], "package.id")?.to_owned(),
            name: text(&p["name"], "package.name")?.to_owned(),
            version: text(&p["version"], "package.version")?.to_owned(),
            source: source.to_owned(),
            place,
            member: false,
        });
    }
    let identities = package_ids(&packages)?;
    let mut ids = BTreeMap::new();
    for (package, id) in packages.iter_mut().zip(identities) {
        ensure!(
            ids.insert(package.cargo_id.clone(), id.clone()).is_none(),
            "Duplicate Cargo package ID"
        );
        package.id = id;
    }
    object(&metadata["resolve"], "Cargo resolve (a resolved metadata graph is required)")?;
    let mut dependencies = vec![];
    for n in array(&metadata["resolve"]["nodes"], "Cargo resolve.nodes")? {
        let from = ids
            .get(text(&n["id"], "resolve node.id")?)
            .context("Cargo resolve references an unknown package")?;
        for dep in array(&n["deps"], "Cargo resolve node.deps")? {
            let to = ids
                .get(text(&dep["pkg"], "dependency.pkg")?)
                .context("Cargo dependency references an unknown package")?;
            let mut kinds = vec![];
            for raw in array(&dep["dep_kinds"], "dependency.dep_kinds")? {
                object(raw, "dependency kind")?;
                let kind = if raw["kind"].is_null() {
                    NORMAL
                } else {
                    text(&raw["kind"], "dependency kind")?
                };
                let target = if raw["target"].is_null() {
                    None
                } else {
                    Some(text(&raw["target"], "dependency target")?.to_owned())
                };
                kinds.push(Kind {
                    kind: kind.to_owned(),
                    target,
                });
            }
            kinds.sort_by_key(|kind| stable(&kind.to_json()));
            dependencies.push(Dependency {
                from: from.clone(),
                to: to.clone(),
                name: text(&dep["name"], "dependency.name")?.to_owned(),
                kinds,
            });
        }
    }
    let mut members = BTreeSet::new();
    for id in strings(&metadata["workspace_members"], "workspace_members")? {
        members.insert(ids.get(&id).context("Cargo workspace references an unknown package")?.clone());
    }
    for package in &mut packages {
        package.member = members.contains(&package.id);
    }
    Ok(Model { packages, dependencies })
}

/// Where a package comes from, without what selects its version: a Git source's requested revision (`?rev=`,
/// `?branch=`, `?tag=`) and resolved commit (`#...`).
pub fn source_identity(source: &str) -> &str {
    let end = source.find(['?', '#']).unwrap_or(source.len());
    &source[..end]
}

/// The semver-compatible line Cargo unifies versions within: `2`, `0.4` or `0.0.3`.
pub fn compatible_line(version: &str) -> String {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let parts: Vec<&str> = core.split('.').collect();
    match parts.as_slice() {
        ["0", "0", patch, ..] => format!("0.0.{patch}"),
        ["0", minor, ..] => format!("0.{minor}"),
        [major, ..] => (*major).to_owned(),
        [] => version.to_owned(),
    }
}

/// `directory` relative to `workspace`, with `/` separators; `..` segments when it lies outside, as a path dependency
/// may.
pub fn workspace_relative(workspace: &str, directory: &Path) -> String {
    let workspace: Vec<_> = Path::new(workspace).components().collect();
    let directory: Vec<_> = directory.components().collect();
    let common = workspace.iter().zip(&directory).take_while(|(a, b)| a == b).count();
    let mut parts = vec!["..".to_owned(); workspace.len() - common];
    parts.extend(
        directory[common..]
            .iter()
            .map(|part| part.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() { ".".into() } else { parts.join("/") }
}

/// Stable package IDs, a function of each package alone (its `name`, `version`, `source` and `place`): its name, its
/// source without a Git revision, and the semver-compatible line Cargo unifies versions within (`@1`, `@0.4`), so a
/// compatible update is one modified package and the ID never depends on which other versions the graph holds. A new
/// major line is another package, as it is to Cargo. Two resolved versions of one line (from two Git revisions) are
/// told apart by their full version. Local packages are identified by name, and by their directory when several share
/// it.
pub fn package_ids(packages: &[Package]) -> Result<Vec<String>> {
    let base = |p: &Package| key(&[PREFIX, &p.name, source_identity(&p.source)]);
    let line = |p: &Package| format!("{}@{}", base(p), percent(&compatible_line(&p.version)));
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    for package in packages {
        let group = if package.source == LOCAL { base(package) } else { line(package) };
        *groups.entry(group).or_default() += 1;
    }
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for package @ Package { name, version, source, .. } in packages {
        let id = if source == LOCAL {
            let id = base(package);
            // Local packages that share a name are told apart by where they live,
            // which, unlike their versions, is how the workspace distinguishes them.
            if groups[&id] > 1 {
                format!("{id}@{}", percent(&package.place))
            } else {
                id
            }
        } else {
            let id = line(package);
            if groups[&id] > 1 {
                format!("{}@{}", base(package), percent(version))
            } else {
                id
            }
        };
        ensure!(
            seen.insert(id.clone()),
            "Cargo resolved {name} {version} more than once from {source}"
        );
        result.push(id);
    }
    Ok(result)
}
