//! The workspace's member packages, selected the way the manager selects them,
//! and their stable identities.

use crate::manager::Manager;
use crate::{installed, lockfile, patterns};
use anyhow::Context as _;
use anyhow::{Result, bail};
use projections_extractor_sdk::{Context, KeyLines, json_pointer, object, parse_json, strings, text, without_bom};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A workspace package: its directory, its manifest and where each of its keys is.
pub struct Package {
    /// Directory relative to the workspace root; empty for the root.
    pub directory: String,
    pub manifest_path: String,
    pub manifest: Value,
    /// Where the manifest writes each key, for evidence's lines.
    pub lines: KeyLines,
}

impl Package {
    /// The package whose manifest is `manifest_path`, in `directory`. A byte order mark is ignored, as npm ignores it.
    pub(crate) fn read(cx: &Context, directory: String, manifest_path: String) -> Result<Self> {
        let source = cx.read_source(&manifest_path)?;
        let source = without_bom(&source);
        let manifest = parse_json(source).with_context(|| format!("Cannot read JSON input {manifest_path}"))?;
        object(&manifest, &manifest_path)?;
        Ok(Self {
            directory,
            manifest_path,
            manifest,
            lines: KeyLines::json(source),
        })
    }

    /// The manifest as evidence, at the line of the key `path` names (`["dependencies", "react"]`) when it has one.
    pub(crate) fn evidence(&self, path: &[&str]) -> Value {
        let mut evidence = json!({"kind": "manifest", "source": self.manifest_path});
        if let Some(line) = self.lines.line(&json_pointer(path)) {
            evidence["location"] = json!({"line": line});
        }
        json!([evidence])
    }
}

/// The workspace's packages: the root and the members its package manager selects.
pub struct Workspace {
    /// The root package first, then members by directory.
    pub packages: Vec<Package>,
    /// Package name to index, for names one package uses.
    pub ids: BTreeMap<String, usize>,
    /// Names several members share (pnpm allows it), each to its members in directory order.
    pub duplicates: BTreeMap<String, Vec<usize>>,
    /// Each package's entity ID.
    pub package_ids: Vec<String>,
    /// Each package's name as its relationships' IDs say it declares them (see `identities`).
    pub owners: Vec<String>,
    /// Directory to package index.
    pub by_directory: BTreeMap<String, usize>,
    /// Entity ID to package index.
    pub by_id: BTreeMap<String, usize>,
}

/// The workspace patterns the manager reads: pnpm reads pnpm-workspace.yaml,
/// npm and Yarn read package.json `workspaces`.
pub(crate) fn selection(
    manager: Manager,
    root_manifest: &Value,
    read_text: &dyn Fn(&str) -> Result<Option<String>>,
) -> Result<patterns::Selection> {
    let declared = match manager {
        Manager::Pnpm => pnpm_patterns(read_text)?,
        _ => match root_manifest.get("workspaces") {
            Some(v) if v.is_object() => match v.get("packages") {
                Some(packages) => strings(packages, "package.json workspaces.packages")?,
                None => vec![],
            },
            Some(v) => strings(v, "package.json workspaces")?,
            None => vec![],
        },
    };
    patterns::Selection::new(&declared, manager)
}

fn pnpm_patterns(read_text: &dyn Fn(&str) -> Result<Option<String>>) -> Result<Vec<String>> {
    let Some(yaml) = read_text("pnpm-workspace.yaml")? else {
        return Ok(vec![]);
    };
    let value = lockfile::yaml(&yaml, "pnpm-workspace.yaml")?;
    match value.get("packages") {
        Some(v) if !v.is_null() => strings(v, "pnpm-workspace.yaml packages"),
        _ => Ok(vec![]),
    }
}

impl Workspace {
    /// Reads the root package and every selected member's manifest.
    pub(crate) fn read(
        cx: &Context,
        files: &[String],
        base: &str,
        manager: Manager,
        selection: &patterns::Selection,
        root: Package,
    ) -> Result<Self> {
        let mut directories: Vec<String> = files
            .iter()
            .filter_map(|file| file.strip_prefix(base))
            .filter_map(|file| file.strip_suffix("/package.json"))
            .filter(|directory| !directory.split('/').any(|s| s == "node_modules"))
            .filter(|directory| selection.matches(directory))
            .map(str::to_owned)
            .collect();
        directories.sort();
        let mut packages = vec![root];
        for directory in directories {
            let manifest_path = format!("{base}{directory}/package.json");
            packages.push(Package::read(cx, directory, manifest_path)?);
        }
        let Identities {
            ids,
            duplicates,
            package_ids,
            owners,
        } = identities(&packages, manager == Manager::Pnpm)?;
        let by_directory = packages.iter().enumerate().map(|(i, p)| (p.directory.clone(), i)).collect();
        let by_id = package_ids.iter().enumerate().map(|(i, id)| (id.clone(), i)).collect();
        Ok(Self {
            packages,
            ids,
            duplicates,
            package_ids,
            owners,
            by_directory,
            by_id,
        })
    }

    pub(crate) fn version(&self, index: usize) -> Option<String> {
        self.packages[index].manifest["version"].as_str().map(str::to_owned)
    }

    /// Of the members sharing `name`, the one a dependency asking for version `wanted` (its range without the
    /// `workspace:` protocol or an alias's name) points at when the lockfile links none of them, as pnpm picks it: the
    /// one whose version it names, else, for any version (`workspace:*`), the highest version, else the first by
    /// directory. Ranges aren't evaluated, so another range takes the first.
    pub(crate) fn namesake(&self, name: &str, wanted: &str) -> Option<usize> {
        let members = self.duplicates.get(name)?;
        let version = |index: usize| self.packages[index].manifest["version"].as_str();
        if let Some(exact) = members.iter().copied().find(|index| version(*index) == Some(wanted)) {
            return Some(exact);
        }
        let any = ["", "*", "^", "~", "x"].contains(&wanted);
        let versioned = members.iter().filter_map(|index| Some((*index, version(*index)?)));
        let highest = any
            .then(|| versioned.min_by(|(_, a), (_, b)| installed::compare_versions(b, a)))
            .flatten()
            .map(|(index, _)| index);
        highest.or_else(|| members.first().copied())
    }

    /// What a limitation says about names several members share, if any do.
    pub(crate) fn duplicate_names(&self) -> Option<String> {
        if self.duplicates.is_empty() {
            return None;
        }
        let names: Vec<String> = self
            .duplicates
            .iter()
            .map(|(name, members)| {
                let places: Vec<&str> = members.iter().map(|index| self.packages[*index].directory.as_str()).collect();
                format!("\"{name}\" ({})", places.join(", "))
            })
            .collect();
        Some(format!(
            "Several workspace packages share a name, which pnpm accepts for packages that aren't published, such as test fixtures: {}. A dependency on a shared name points at the package the lockfile links or installs; without either, at the one whose version it names, else the highest version for any version, else the first by directory.",
            names.join("; ")
        ))
    }

    pub(crate) fn entities(&self) -> Vec<Value> {
        self.packages
            .iter()
            .zip(&self.package_ids)
            .map(|(package, id)| {
                let label = match package.manifest["name"].as_str() {
                    Some(name) => name,
                    None if package.directory.is_empty() => "(workspace root)",
                    None => &package.directory,
                };
                let mut data = json!({"workspaceMember":true,"path":if package.directory.is_empty() {"."} else {&package.directory}});
                if let Some(name) = package.manifest["name"].as_str() {
                    data["name"] = json!(name);
                }
                if let Some(version) = package.manifest["version"].as_str() {
                    data["version"] = json!(version);
                }
                json!({"id":id,"kind":"package","label":label,"data":data,"confidence":"authoritative",
                    "evidence":package.evidence(&["name"])})
            })
            .collect()
    }
}

struct Identities {
    ids: BTreeMap<String, usize>,
    duplicates: BTreeMap<String, Vec<usize>>,
    package_ids: Vec<String>,
    owners: Vec<String>,
}

/// A workspace package's identity is its place in the workspace, never its name, so a name another package takes (a
/// rename onto it, a copy pnpm accepts, the root's) changes no other package's identity, and a package renamed in place
/// is modified rather than removed and added: the root is `workspace-root`, each member `workspace:./<directory>` (a
/// package name never starts with `.`). A package's owner, which its relationships' IDs name, is its place too: `.` for
/// the root and `./<directory>` for a member. Names still resolve dependencies: each name one member uses, or the
/// root's where no member uses it, refers to that package. Members sharing a name are allowed where the manager accepts
/// them (`shared`, as pnpm does); npm, Yarn and Bun refuse such a workspace, so there they are an error.
fn identities(packages: &[Package], shared: bool) -> Result<Identities> {
    let names = packages
        .iter()
        .map(|package| match package.manifest.get("name") {
            Some(v) if !v.is_null() => Ok(Some(text(v, &format!("{}: name", package.manifest_path))?.to_owned())),
            _ => Ok(None),
        })
        .collect::<Result<Vec<Option<String>>>>()?;
    let mut members: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, name) in names.iter().enumerate().skip(1) {
        if let Some(name) = name {
            members.entry(name.clone()).or_default().push(index);
        }
    }
    let (duplicates, unique): (BTreeMap<String, Vec<usize>>, BTreeMap<String, Vec<usize>>) =
        members.into_iter().partition(|(_, indexes)| indexes.len() > 1);
    if let Some((name, indexes)) = duplicates.iter().next().filter(|_| !shared) {
        bail!(
            "Duplicate workspace package name \"{name}\": {} and {} both use it. This package manager refuses two workspace packages with one name; rename one",
            packages[indexes[0]].manifest_path,
            packages[indexes[1]].manifest_path
        );
    }
    let mut ids: BTreeMap<String, usize> = unique.into_iter().map(|(name, indexes)| (name, indexes[0])).collect();
    // The root's name refers to it unless a member uses it too.
    if let Some(name) = names[0]
        .as_ref()
        .filter(|name| !ids.contains_key(*name) && !duplicates.contains_key(*name))
    {
        ids.insert(name.clone(), 0);
    }
    let (package_ids, owners) = packages
        .iter()
        .enumerate()
        .map(|(index, package)| {
            if index == 0 {
                ("workspace-root".to_owned(), ".".to_owned())
            } else {
                let place = format!("./{}", package.directory);
                (format!("workspace:{place}"), place)
            }
        })
        .unzip();
    Ok(Identities {
        ids,
        duplicates,
        package_ids,
        owners,
    })
}
