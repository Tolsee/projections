//! Dependencies the workspace packages declare, and what each resolves to.

use crate::lockfile::{Lockfile, Target};
use crate::workspace::Workspace;
use crate::{Graph, Manager};
use anyhow::{Context as _, Result, bail, ensure};
use projections_extractor_sdk::object;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const KINDS: [&str; 4] = ["dependencies", "devDependencies", "peerDependencies", "optionalDependencies"];

/// A declaration's target: a workspace package, an installed package (an index
/// into the lockfile's packages) or, unresolved, a name.
pub(crate) enum To {
    Workspace(usize),
    Installed(usize),
    Unresolved(String),
}

pub(crate) struct Declaration {
    id: String,
    /// The declaring workspace package.
    from: usize,
    pub to: To,
    kind: &'static str,
    range: String,
    data: Value,
    /// Where the manifest declares it: the line of its key.
    evidence: Value,
}

/// Every declared dependency, in package, kind and key order; dependencies the
/// lockfile should have resolved but didn't are added to `unresolved`.
pub(crate) fn declare(
    workspace: &Workspace,
    manager: Manager,
    lockfile: Option<&Lockfile>,
    unresolved: &mut Vec<Value>,
) -> Result<Vec<Declaration>> {
    let mut declarations = vec![];
    for (index, package) in workspace.packages.iter().enumerate() {
        let owner = workspace.owners[index].as_str();
        for kind in KINDS {
            let Some(dependencies) = package.manifest.get(kind) else {
                continue;
            };
            let dependencies = object(dependencies, &format!("{}: {kind}", package.manifest_path))?;
            for (key, range) in dependencies {
                let range = range
                    .as_str()
                    .with_context(|| format!("{}: {kind}.{key} must be a version string", package.manifest_path))?;
                let declared = Declared {
                    index,
                    owner,
                    kind,
                    key,
                    range,
                    manager,
                };
                declarations.push(declared.resolve(workspace, lockfile, unresolved)?);
            }
        }
    }
    Ok(declarations)
}

/// One dependency as a manifest declares it.
struct Declared<'a> {
    index: usize,
    owner: &'a str,
    kind: &'static str,
    key: &'a str,
    range: &'a str,
    manager: Manager,
}

impl Declared<'_> {
    fn resolve(&self, workspace: &Workspace, lockfile: Option<&Lockfile>, unresolved: &mut Vec<Value>) -> Result<Declaration> {
        let Self {
            index,
            owner,
            kind,
            key,
            range,
            manager,
        } = *self;
        let package = &workspace.packages[index];
        let alias = workspace_alias(range).filter(|_| manager.workspace_aliases());
        let target_name = match alias {
            Some((name, _)) => name.to_owned(),
            None => target(key, range)?,
        };
        let shared = workspace.duplicates.contains_key(&target_name);
        let named = workspace.ids.get(&target_name).copied();
        if range.starts_with("workspace:") && named.is_none() && !shared {
            bail!(
                "{}: {kind}.{key} uses the workspace: protocol, but no workspace package is named {target_name}{}",
                package.manifest_path,
                unknown_workspace_hint(workspace, manager, key, range)
            );
        }
        let resolution = lockfile.and_then(|l| l.resolve(&package.directory, key, range, named.is_some() || shared));
        // The version a workspace link asks for, after its protocol and any alias's name.
        let wanted = match alias {
            Some((_, version)) => version,
            None => range.strip_prefix("workspace:").unwrap_or(range),
        };
        // A name members share is one of them unless the lockfile installed it from a registry instead.
        let workspace_target = match resolution {
            Some(Target::Package(_)) if shared => None,
            _ => named.or_else(|| workspace.namesake(&target_name, wanted)),
        };
        let (to, resolved, missing) = destination(workspace, lockfile, &target_name, workspace_target, resolution);
        if missing && lockfile.is_some() && kind != "peerDependencies" {
            unresolved.push(json!([owner, kind, key]));
        }
        let mut data = json!({"type":kind,"version":range});
        if let Some(resolved) = resolved {
            data["resolved"] = json!(resolved);
        }
        if key != target_name {
            data["alias"] = json!(key);
        }
        Ok(Declaration {
            id: format!("dependency:{}", serde_json::to_string(&json!([owner, kind, key]))?),
            from: index,
            to,
            kind,
            range: range.to_owned(),
            data,
            evidence: package.evidence(&[kind, key]),
        })
    }
}

/// Where a declaration points, the version it resolved to, and whether the
/// lockfile left it unresolved.
fn destination(
    workspace: &Workspace,
    lockfile: Option<&Lockfile>,
    target_name: &str,
    workspace_target: Option<usize>,
    resolution: Option<Target>,
) -> (To, Option<String>, bool) {
    let installed_version = |installed: usize| lockfile.map(|l| l.packages[installed].version.clone());
    match (workspace_target, resolution) {
        (_, Some(Target::Workspace(directory))) => {
            let linked = workspace.by_directory.get(directory.as_str()).copied();
            // Of the members sharing a name, the lockfile's link says which one is meant.
            let chosen = if workspace.duplicates.contains_key(target_name) {
                linked.or(workspace_target)
            } else {
                workspace_target.or(linked)
            };
            match chosen {
                Some(i) => (To::Workspace(i), linked.and_then(|l| workspace.version(l)), false),
                None => (To::Unresolved(target_name.to_owned()), None, false),
            }
        }
        (Some(i), Some(Target::WorkspaceName)) => (To::Workspace(i), workspace.version(i), false),
        (Some(i), Some(Target::Package(installed))) => (To::Workspace(i), installed_version(installed), false),
        (Some(i), None) => (To::Workspace(i), None, true),
        (None, Some(Target::Package(installed))) => (To::Installed(installed), installed_version(installed), false),
        (None, Some(Target::WorkspaceName) | None) => (To::Unresolved(target_name.to_owned()), None, true),
    }
}

/// The package a dependency installs: its key, or the name an `npm:` alias names.
fn target(key: &str, range: &str) -> Result<String> {
    let Some(aliased) = range.strip_prefix("npm:") else {
        return Ok(key.to_owned());
    };
    let name = match aliased[1.min(aliased.len())..].find('@') {
        Some(at) => &aliased[..at + 1],
        None => aliased,
    };
    ensure!(!name.is_empty(), "Dependency {key} has an npm: alias without a package name");
    Ok(name.to_owned())
}

/// The workspace package and range a `workspace:<name>@<range>` alias names (`workspace:@scope/app@*`,
/// `workspace:app@^1.0.0`), split as pnpm splits it: `workspace:(?:(?<alias>[^._/][^@]*)@)?(?<version>.*)`. The name
/// runs to the first `@` after its first character, so a scope's own `@` stays in it, and the `@` is required: pnpm
/// reads `workspace:@scope/app` as a version of the dependency's key, not as an alias. A path (`workspace:../app`) or
/// a version (`workspace:^1.0.0`) is no alias.
fn workspace_alias(range: &str) -> Option<(&str, &str)> {
    let rest = range.strip_prefix("workspace:")?;
    let first = rest.chars().next().filter(|c| !['.', '_', '/'].contains(c))?;
    let at = rest[first.len_utf8()..].find('@')? + first.len_utf8();
    Some((&rest[..at], &rest[at + 1..]))
}

/// What to add to the failure for a `workspace:` dependency naming no workspace package, when the range shows what
/// was meant: an alias the manager doesn't read, or a workspace package's name without the `@<range>` an alias needs.
fn unknown_workspace_hint(workspace: &Workspace, manager: Manager, key: &str, range: &str) -> String {
    if let Some((name, _)) = workspace_alias(range).filter(|_| !manager.workspace_aliases()) {
        return format!(
            ". {range} installs {name} under the name {key}, an alias pnpm and Bun accept but {} doesn't",
            manager.name()
        );
    }
    let bare = range.strip_prefix("workspace:").unwrap_or(range);
    let names_a_package = workspace.ids.contains_key(bare) || workspace.duplicates.contains_key(bare);
    if manager.workspace_aliases() && names_a_package {
        return format!(". To install {bare} under the name {key}, give the alias a range: workspace:{bare}@*");
    }
    String::new()
}

/// The installed packages the declarations pull in, once per declaration: peer
/// dependencies are left out, as only some managers lock them to a copy.
pub(crate) fn installed_targets(declarations: &[Declaration]) -> Vec<usize> {
    declarations
        .iter()
        .filter(|declaration| declaration.kind != "peerDependencies")
        .filter_map(|declaration| match declaration.to {
            To::Installed(index) => Some(index),
            _ => None,
        })
        .collect()
}

/// The declarations' relationships, with an external package for each
/// unresolved name.
pub(crate) fn relate(declarations: Vec<Declaration>, workspace: &Workspace, installed_ids: &BTreeMap<usize, String>, graph: &mut Graph) {
    for declaration in declarations {
        let to = match declaration.to {
            To::Workspace(i) => workspace.package_ids[i].clone(),
            To::Installed(i) => installed_ids[&i].clone(),
            To::Unresolved(name) => {
                let id = format!("package:{name}");
                graph.external.entry(id.clone()).or_insert_with(
                    || json!({"id":id,"kind":"external-package","label":name,"data":{"name":name},"confidence":"authoritative"}),
                );
                id
            }
        };
        let from = declaration.from;
        graph.relationships.push(json!({
            "id":declaration.id,"from":workspace.package_ids[from],"to":to,"kind":declaration.kind,"label":declaration.range,"data":declaration.data,
            "confidence":"authoritative","evidence":declaration.evidence
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::workspace_alias;

    /// pnpm's own table for the `workspace:` grammar: an alias needs a name and an `@`, and a path is never one.
    #[test]
    fn workspace_aliases_split_as_pnpm_splits_them() {
        for (range, split) in [
            ("workspace:foo@*", Some(("foo", "*"))),
            ("workspace:foo@^", Some(("foo", "^"))),
            ("workspace:foo@0.1.2", Some(("foo", "0.1.2"))),
            ("workspace:@foo/bar@~", Some(("@foo/bar", "~"))),
            ("workspace:@foo/bar@^1.0.0", Some(("@foo/bar", "^1.0.0"))),
            ("workspace:@foo/bar@", Some(("@foo/bar", ""))),
            ("workspace:@foo/bar", None),
            ("workspace:foo", None),
            ("workspace:*", None),
            ("workspace:^1.0.0", None),
            ("workspace:", None),
            ("workspace:./foo", None),
            ("workspace:../foo@1.0.0", None),
            ("workspace:_foo@1.0.0", None),
            ("workspace:/abs/foo@1", None),
            ("npm:foo@1.0.0", None),
        ] {
            assert_eq!(workspace_alias(range), split, "{range}");
        }
    }
}
