//! Stable entity IDs for projects and packages.

use crate::paths::shown;
use projections_extractor_sdk::{key, percent};
use std::collections::BTreeSet;

/// A project's ID: its directory (`project:.`, `project:packages%2Fbilling`), which, unlike its name, every manifest
/// has and no other shares.
pub fn project(directory: &str) -> String {
    key(&["project", shown(directory)])
}

/// What an unlocked package's ID adds when the repository's one lockfile locks a package of the same name.
const UNLOCKED: &str = "unlocked";

/// Package IDs, each a function of the package's own context, never of how other lockfiles pin it, so an update in
/// one lockfile is a modified package and never moves another's:
///
/// - With one lockfile, a package's name is its identity (`package:symfony%2Fconsole`): Composer locks one version of a
///   package per lockfile, so an upgrade, even a major one, is one modified package.
/// - With several, each lockfile's package is named by the directory of the project whose lockfile it is
///   (`package:symfony%2Fconsole@apps%2Fadmin`), whether or not the others pin it alike.
/// - A package no lockfile locks for its requirer keeps the bare name, or `@unlocked` beside the one lockfile's
///   package of that name.
pub(crate) struct Packages {
    lockfiles: usize,
    /// The names the repository's one lockfile locks.
    locked: BTreeSet<String>,
}

impl Packages {
    pub(crate) fn new(lockfiles: usize) -> Self {
        Self {
            lockfiles,
            locked: BTreeSet::new(),
        }
    }

    fn several(&self) -> bool {
        self.lockfiles > 1
    }

    /// Records that a lockfile locks `name`.
    pub(crate) fn lock(&mut self, name: &str) {
        self.locked.insert(name.to_owned());
    }

    /// The ID of `name` as locked by the lockfile of the project in `directory`, or unlocked (`None`).
    pub(crate) fn id(&self, name: &str, directory: Option<&str>) -> String {
        let base = key(&["package", name]);
        match directory {
            Some(directory) if self.several() => format!("{base}@{}", percent(shown(directory))),
            None if !self.several() && self.locked.contains(name) => format!("{base}@{UNLOCKED}"),
            _ => base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_lockfile_names_packages_by_name_and_several_by_their_lockfile() {
        let mut one = Packages::new(1);
        one.lock("symfony/console");
        assert_eq!(one.id("symfony/console", Some("")), "package:symfony%2Fconsole");
        assert_eq!(one.id("symfony/console", None), "package:symfony%2Fconsole@unlocked");
        assert_eq!(one.id("psr/log", None), "package:psr%2Flog");
        // With several, a package's ID is its lockfile's, however the others pin it.
        let several = Packages::new(2);
        assert_eq!(several.id("psr/log", Some("")), "package:psr%2Flog@.");
        assert_eq!(several.id("psr/log", Some("apps/admin")), "package:psr%2Flog@apps%2Fadmin");
        assert_eq!(several.id("psr/log", None), "package:psr%2Flog");
    }
}
