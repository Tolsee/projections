//! What a project's and a locked package's cards carry.

use crate::lockfile::Locked;
use crate::manifest::{Manifest, PHP, Requirement, is_platform};
use crate::paths::shown;
use crate::resolve::Resolver;
use serde_json::{Value, json};

/// A requirement as Composer prints one, its name then its constraint (`ext-intl *`): a list of them reads, on a card,
/// as the members it gained and lost.
fn written(requirement: &Requirement) -> String {
    format!("{} {}", requirement.name, requirement.constraint)
}

/// The project's own data: where it is, its manifest's name, type and version, the lockfile it is resolved with, the
/// PHP version it requires (`php`), its other platform requirements (`platform`, and `platformDev` for
/// `require-dev`'s), and what it replaces that isn't a project of the repository or provides, each a list of
/// [`written`] requirements.
pub(crate) fn project_data(project: &Manifest, lockfile: Option<&str>, resolver: &Resolver) -> Value {
    let mut data = json!({"path": shown(&project.directory)});
    let fields = [
        ("name", project.name.as_deref()),
        ("type", project.kind.as_deref()),
        ("version", project.version.as_deref()),
        ("lockfile", lockfile),
    ];
    for (field, value) in fields {
        if let Some(value) = value {
            data[field] = json!(value);
        }
    }
    if let Some(php) = project.require.iter().find(|requirement| requirement.name == PHP) {
        data["php"] = json!(php.constraint);
    }
    let platform = |requirement: &&Requirement, skip_php: bool| is_platform(&requirement.name) && !(skip_php && requirement.name == PHP);
    let replaced_outside = |requirement: &&Requirement| !resolver.by_name.contains_key(requirement.name.as_str());
    let lists: [(&str, Vec<&Requirement>); 4] = [
        (
            "platform",
            project.require.iter().filter(|requirement| platform(requirement, true)).collect(),
        ),
        (
            "platformDev",
            project
                .require_dev
                .iter()
                .filter(|requirement| platform(requirement, false))
                .collect(),
        ),
        ("replace", project.replace.iter().filter(replaced_outside).collect()),
        ("provide", project.provide.iter().collect()),
    ];
    for (field, requirements) in lists {
        if !requirements.is_empty() {
            data[field] = json!(requirements.iter().map(|requirement| written(requirement)).collect::<Vec<_>>());
        }
    }
    data
}

/// A locked package's data: its version, where it comes from and the reference it pins, whether only development
/// requirements need it, and a path repository's directory outside the repository's projects.
pub(crate) fn locked_data(package: &Locked) -> Value {
    let mut data = json!({"version": package.version});
    for (field, value) in [
        ("source", &package.source),
        ("reference", &package.reference),
        ("path", &package.path),
    ] {
        if let Some(value) = value {
            data[field] = json!(value);
        }
    }
    if package.dev {
        data["dev"] = json!(true);
    }
    data
}
