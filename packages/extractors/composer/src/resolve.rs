//! How a requirement resolves: against a project's lockfile, the repository's own projects (through path repositories
//! and `replace`), and the packages a lockfile locks that replace or provide it.

use crate::constraint::offers;
use crate::lockfile::Lockfile;
use crate::manifest::{Manifest, Requirement};
use crate::paths::{glob_matches, is_glob, join};
use std::collections::{BTreeMap, BTreeSet};

/// A project's lockfile, and where each package it locks is installed from.
pub struct Lock {
    /// The project whose lockfile it is.
    pub project: usize,
    /// That project's directory.
    pub directory: String,
    pub lockfile: Lockfile,
    /// For each locked package, the project a path repository installs it from, if any.
    pub local: Vec<Option<usize>>,
    /// Package name to its index.
    by_name: BTreeMap<String, usize>,
}

impl Lock {
    /// `lockfile`, the lockfile of `projects[project]`, with the project each package a path repository installs is.
    pub fn new(project: usize, lockfile: Lockfile, projects: &[Manifest]) -> Self {
        let mut lock = Self {
            project,
            directory: String::new(),
            lockfile,
            local: vec![],
            by_name: BTreeMap::new(),
        };
        lock.reindex(projects);
        lock
    }

    /// Derives [`Lock::directory`], [`Lock::local`] and the name index again from the lockfile's packages and
    /// `projects`, as [`Lock::new`] does: after a pass adds, removes or renames packages, or changes the projects. The
    /// graph pass does it before drawing, so a pass before it needs no more than its edit.
    pub fn reindex(&mut self, projects: &[Manifest]) {
        let directory = &projects[self.project].directory;
        self.local = self
            .lockfile
            .packages
            .iter()
            .map(|package| {
                let path = join(directory, package.path.as_deref()?)?;
                projects.iter().position(|candidate| candidate.directory == path)
            })
            .collect();
        self.by_name = self
            .lockfile
            .packages
            .iter()
            .enumerate()
            .map(|(index, package)| (package.name.clone(), index))
            .collect();
        self.directory = directory.clone();
    }
}

/// What a requirement leads to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Target<'a> {
    /// A project in the repository.
    Project(usize),
    /// A package a lockfile locks: the lock and the package's index there.
    Locked(usize, usize),
    /// A package no lockfile locks for the requirer, by name.
    Unlocked(&'a str),
}

/// How a requirement resolved.
pub(crate) enum Resolution<'a> {
    /// To these, each with the version locked for it when a lockfile locks it.
    To(Vec<(Target<'a>, Option<&'a str>)>),
    /// A name a project replaces with no project of that name (Symfony's `symfony/polyfill-*` trick): nothing
    /// installs it, so nothing is drawn.
    Replaced,
}

/// How a lockfile resolved a requirement.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Locking {
    /// The lockfile resolved it: a project's own lockfile, any requirement of a project a lockfile installs from a
    /// path repository, or a locked package's.
    Resolved,
    /// Borrowed from another project's lockfile, which didn't resolve it: Composer installs a path package's
    /// `require`, never its `require-dev`, which only its own lockfile would lock.
    Borrowed,
}

/// Resolves requirement names against the repository's projects and lockfiles.
pub(crate) struct Resolver<'a> {
    pub locks: &'a [Lock],
    /// Project name to the first project (by directory) with it.
    pub by_name: BTreeMap<&'a str, usize>,
    /// Projects some project's path repository installs from.
    path_installed: BTreeSet<usize>,
    /// Name to the first project (by directory) that replaces it.
    replaced: BTreeMap<&'a str, usize>,
}

impl<'a> Resolver<'a> {
    pub(crate) fn new(projects: &'a [Manifest], locks: &'a [Lock]) -> Self {
        let mut by_name = BTreeMap::new();
        let mut replaced = BTreeMap::new();
        for (index, project) in projects.iter().enumerate() {
            if let Some(name) = &project.name {
                by_name.entry(name.as_str()).or_insert(index);
            }
            for replace in &project.replace {
                replaced.entry(replace.name.as_str()).or_insert(index);
            }
        }
        let path_installed = projects
            .iter()
            .flat_map(|project| project.path_repositories.iter().map(move |url| (project, url)))
            .flat_map(|(project, url)| installed_from(projects, &project.directory, url))
            .collect();
        Self {
            locks,
            by_name,
            path_installed,
            replaced,
        }
    }

    /// The project a name means in the repository, when it means one: the project of that name, when some path
    /// repository installs from it or some project replaces the name (a split monorepo's root replacing the packages
    /// it splits out). Composer reads repositories from the root package only, but a monorepo's packages declare their
    /// path repositories in whichever manifest installs them, so any project's count.
    fn local(&self, name: &str) -> Option<usize> {
        let project = *self.by_name.get(name)?;
        (self.path_installed.contains(&project) || self.replaced.contains_key(name)).then_some(project)
    }

    /// What `name`, required with lockfile `lock` (the requirer's, if it has one), leads to, by the first rule that
    /// applies:
    ///
    /// 1. The package the lockfile locks by that name: the project a path repository installs it from, else the
    ///    locked package.
    /// 2. The project the name means in the repository ([`Resolver::local`]): a path repository's, or one replaced.
    /// 3. The packages the lockfile locks that replace or provide it (`psr/log-implementation`) at a version the
    ///    requirement's constraint accepts ([`offers`]).
    /// 4. A name a project replaces with no project of that name: nothing ([`Resolution::Replaced`]).
    /// 5. Otherwise, the package unlocked: without a lockfile, a project's requirements are only constraints.
    pub(crate) fn resolve(&self, lock: Option<usize>, requirement: &'a Requirement) -> Resolution<'a> {
        let name = requirement.name.as_str();
        if let Some(lock) = lock
            && let Some(index) = self.locks[lock].by_name.get(name)
        {
            let version = Some(self.locks[lock].lockfile.packages[*index].version.as_str());
            let target = match self.locks[lock].local[*index] {
                Some(project) => Target::Project(project),
                None => Target::Locked(lock, *index),
            };
            return Resolution::To(vec![(target, version)]);
        }
        if let Some(project) = self.local(name) {
            return Resolution::To(vec![(Target::Project(project), None)]);
        }
        if let Some(lock) = lock {
            let standing_in: Vec<(Target, Option<&str>)> = self.locks[lock]
                .lockfile
                .packages
                .iter()
                .enumerate()
                .filter(|(_, package)| {
                    package
                        .replace
                        .iter()
                        .chain(&package.provide)
                        .any(|offer| offer.name == name && offers(&offer.constraint, &package.version, &requirement.constraint))
                })
                .map(|(index, package)| {
                    let target = match self.locks[lock].local[index] {
                        Some(project) => Target::Project(project),
                        None => Target::Locked(lock, index),
                    };
                    (target, Some(package.version.as_str()))
                })
                .collect();
            if !standing_in.is_empty() {
                return Resolution::To(standing_in);
            }
        }
        if self.replaced.contains_key(name) {
            return Resolution::Replaced;
        }
        Resolution::To(vec![(Target::Unlocked(name), None)])
    }
}

/// The projects `url`, a path repository of the project in `directory`, installs from: the one it names, or each one
/// its glob matches (`packages/*`).
fn installed_from(projects: &[Manifest], directory: &str, url: &str) -> Vec<usize> {
    let Some(path) = join(directory, url) else {
        return vec![];
    };
    let glob = is_glob(&path);
    projects
        .iter()
        .enumerate()
        .filter(|(_, project)| {
            if glob {
                glob_matches(&path, &project.directory)
            } else {
                project.directory == path
            }
        })
        .map(|(index, _)| index)
        .collect()
}

/// Each project's lockfile: its own, else the lockfile of a project that installs it from a path repository (which
/// locks what it requires), else none.
pub(crate) fn governing(projects: &[Manifest], locks: &[Lock]) -> Vec<Option<usize>> {
    (0..projects.len())
        .map(|project| {
            locks
                .iter()
                .position(|lock| lock.project == project)
                .or_else(|| locks.iter().position(|lock| lock.local.contains(&Some(project))))
        })
        .collect()
}
