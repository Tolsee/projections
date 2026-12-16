//! Each built-in extractor's discovery policy, registered by its catalog ID beside the discovery code it uses: which
//! detected files hold what it reads, whether the project shows what it needs, what explore proposes (the template's
//! one generic proposal, nothing, or its own proposals) and how a template proposal is prepared, and whose prepare
//! steps a proposal runs. Explore looks each extractor's policy up by its ID, so adding an extractor never edits
//! explore's loop. Every catalogued extractor has exactly one policy, one that detects nothing included: a built-in
//! without one doesn't compile.

use super::Listing;
use super::committed::Committed;
use super::steps::Toolchain;
use crate::{extractors, runtime::Runner};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// A detected file, under the first detection pattern that matched it.
pub(super) type Match<'a> = (&'a str, &'a String);

/// What a policy decides one extractor's proposals from.
pub(super) struct Scan<'a> {
    pub(super) runner: &'a Runner,
    /// The repository's root; `crate::project::directory` names the project in it.
    pub(super) root: &'a Path,
    /// The extractor's catalog descriptor.
    pub(super) descriptor: &'a Value,
    /// The extractor's catalog ID.
    pub(super) id: &'a str,
    pub(super) listing: &'a Listing<'a>,
    /// The files its detection patterns were matched against: [`Listing::files`] for one that reads the whole
    /// repository, else [`Listing::subjects`].
    pub(super) detectable: &'a [String],
    pub(super) committed: &'a Committed<'a>,
    /// The repository's authored definitions, so a proposal says when one already adopts it.
    pub(super) authored: &'a [&'a Value],
    /// The files `.gitattributes` marks vendored.
    pub(super) vendored: &'a BTreeSet<String>,
}

/// What explore proposes for one extractor.
pub(super) enum Outcome<'a> {
    /// The template's one generic proposal, its basis these detected files.
    Template(Vec<Match<'a>>),
    /// Nothing.
    Suppress,
    /// These proposals, in place of the template's.
    Propose(Vec<Value>),
}

impl<'a> Outcome<'a> {
    /// `found`, or nothing when it is empty.
    pub(super) fn of(found: Vec<Value>) -> Self {
        if found.is_empty() { Self::Suppress } else { Self::Propose(found) }
    }

    /// The extractor's own proposals when it has any to make (`found`, even none), else the template's from `matched`.
    pub(super) fn or_template(found: Option<Vec<Value>>, matched: Vec<Match<'a>>) -> Self {
        match found {
            Some(found) => Self::of(found),
            None => Self::Template(matched),
        }
    }
}

/// The detected files that hold what the extractor reads, of those its patterns matched.
pub(super) type Detect = for<'a> fn(&Scan<'a>, Vec<Match<'a>>) -> Vec<Match<'a>>;
/// Whether the project shows what the extractor needs (the framework it reads), though its files were detected.
pub(super) type Applies = for<'a> fn(&Scan<'a>, &[Match<'a>]) -> bool;
/// What explore proposes, from the detected files.
pub(super) type Propose = for<'a> fn(&Scan<'a>, Vec<Match<'a>>) -> Outcome<'a>;
/// Prepares the template's proposal (its `definition`, from the detected files, with the authored definition that
/// adopts it), returning what it needs: `None` for no `needs` at all.
pub(super) type Prepare = for<'a> fn(&mut Value, &Scan<'a>, &[Match<'a>], Option<&Value>) -> Option<Vec<Value>>;

/// One built-in extractor's discovery policy.
pub(super) struct Policy {
    /// Its catalog ID.
    pub(super) id: &'static str,
    /// Whether explore proposes it at all: one that detects no files (it reads the whole repository, or runs a command
    /// a definition names) is only ever authored.
    pub(super) discoverable: bool,
    pub(super) detect: Detect,
    pub(super) applies: Applies,
    pub(super) propose: Propose,
    pub(super) prepare: Prepare,
    /// The toolchain whose prepare steps its proposals run; `None` where explore can't tell, so they run every step.
    pub(super) toolchain: Option<Toolchain>,
}

impl Policy {
    /// The template's one proposal wherever the extractor's patterns match.
    pub(super) const fn template(id: &'static str) -> Self {
        Self {
            id,
            discoverable: true,
            detect: |_, matched| matched,
            applies: |_, _| true,
            propose: |_, matched| Outcome::Template(matched),
            prepare: |_, _, _, _| None,
            toolchain: None,
        }
    }

    /// Never proposed: the extractor detects no files.
    pub(super) const fn undiscoverable(id: &'static str) -> Self {
        Self {
            discoverable: false,
            ..Self::template(id)
        }
    }

    /// One proposal per detected file, as [`each_file`] proposes.
    pub(super) const fn each_file(id: &'static str) -> Self {
        Self::template(id).propose(|scan, matched| Outcome::of(each_file(scan, &matched)))
    }

    pub(super) const fn detect(self, detect: Detect) -> Self {
        Self { detect, ..self }
    }

    pub(super) const fn applies(self, applies: Applies) -> Self {
        Self { applies, ..self }
    }

    pub(super) const fn propose(self, propose: Propose) -> Self {
        Self { propose, ..self }
    }

    pub(super) const fn prepare(self, prepare: Prepare) -> Self {
        Self { prepare, ..self }
    }

    pub(super) const fn toolchain(self, toolchain: Toolchain) -> Self {
        Self {
            toolchain: Some(toolchain),
            ..self
        }
    }
}

/// One proposal per detected file, its catalog per-file input naming the file ([`extractors::per_file_input`]).
pub(super) fn each_file(scan: &Scan, matched: &[Match]) -> Vec<Value> {
    extractors::per_file_input(scan.id)
        .map(|input| super::per_file(scan.descriptor, input, matched, scan.authored))
        .unwrap_or_default()
}

/// The configuration a template proposal `needs`, as [`Prepare`] returns it: `None` when it needs none.
pub(super) fn configuration(needs: Vec<Value>) -> Option<Vec<Value>> {
    (!needs.is_empty()).then_some(needs)
}

/// The extractors no family module discovers: the template's proposal, or none.
const PLAIN: &[Policy] = &[
    Policy::template("workspace-dependencies"),
    Policy::undiscoverable("repository-map"),
    Policy::template("swift-public-api").toolchain(Toolchain::Swift),
    Policy::template("swift-package-dependencies").toolchain(Toolchain::Swift),
    Policy::template("xcode-modules").toolchain(Toolchain::Swift),
    Policy::template("composer-dependencies"),
    Policy::each_file("github-actions-jobs"),
    Policy::template("github-agentic-workflows"),
    Policy::template("openrewrite-data-tables"),
    Policy::undiscoverable("code-statistics"),
    Policy::template("rails-schema"),
    Policy::template("rails-routes"),
    Policy::template("renderer-scenarios"),
    Policy::undiscoverable("command-output"),
];

/// Every policy, by the module that registers it.
const FAMILIES: &[&[Policy]] = &[
    PLAIN,
    super::aspire::POLICIES,
    super::azure::POLICIES,
    super::django::POLICIES,
    super::dotnet::POLICIES,
    super::efcore::POLICIES,
    super::effect::POLICIES,
    super::elixir::POLICIES,
    super::go::POLICIES,
    super::go_orm::POLICIES,
    super::jpa::POLICIES,
    super::kubernetes::POLICIES,
    super::laravel::POLICIES,
    super::lockfiles::POLICIES,
    super::nestjs::POLICIES,
    super::nuget::POLICIES,
    super::openapi::POLICIES,
    super::php_api::POLICIES,
    super::prisma::POLICIES,
    super::python::POLICIES,
    super::python_api::POLICIES,
    super::rust::POLICIES,
    super::scip::POLICIES,
    super::spring::POLICIES,
    super::terraform::POLICIES,
    super::tetragon::POLICIES,
    super::typescript::POLICIES,
];

/// The discovery policy of the built-in extractor `id`.
pub(super) fn of(id: &str) -> Option<&'static Policy> {
    FAMILIES.iter().flat_map(|family| family.iter()).find(|policy| policy.id == id)
}

/// A built-in extractor without exactly one discovery policy, or a policy of no built-in extractor, fails to compile:
/// the error names the function that failed and the ID.
const _: () = each_built_in_has_one_policy(extractors::IDS);
const _: () = each_policy_is_of_a_built_in(extractors::IDS);

const fn each_built_in_has_one_policy(ids: &[&str]) {
    let mut index = 0;
    while index < ids.len() {
        if policies_of(ids[index]) != 1 {
            panic!("{}", ids[index]);
        }
        index += 1;
    }
}

const fn each_policy_is_of_a_built_in(ids: &[&str]) {
    let mut family = 0;
    while family < FAMILIES.len() {
        let mut index = 0;
        while index < FAMILIES[family].len() {
            if !listed(ids, FAMILIES[family][index].id) {
                panic!("{}", FAMILIES[family][index].id);
            }
            index += 1;
        }
        family += 1;
    }
}

/// How many policies `id` has.
const fn policies_of(id: &str) -> usize {
    let mut count = 0;
    let mut family = 0;
    while family < FAMILIES.len() {
        let mut index = 0;
        while index < FAMILIES[family].len() {
            if same(FAMILIES[family][index].id, id) {
                count += 1;
            }
            index += 1;
        }
        family += 1;
    }
    count
}

const fn listed(ids: &[&str], id: &str) -> bool {
    let mut index = 0;
    while index < ids.len() {
        if same(ids[index], id) {
            return true;
        }
        index += 1;
    }
    false
}

const fn same(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogued_extractor_has_one_discovery_policy_or_is_marked_undiscoverable() {
        let catalog = extractors::catalog();
        for descriptor in catalog["extractors"].as_array().unwrap() {
            let id = descriptor["id"].as_str().unwrap();
            assert_eq!(
                policies_of(id),
                1,
                "{id} needs exactly one discovery policy in an explore module's POLICIES"
            );
            let detects = descriptor["detects"].as_array().is_some_and(|patterns| !patterns.is_empty());
            assert_eq!(
                of(id).unwrap().discoverable,
                detects,
                "{id}: a policy is undiscoverable exactly when the extractor detects no files"
            );
        }
        for policy in FAMILIES.iter().flat_map(|family| family.iter()) {
            assert!(extractors::IDS.contains(&policy.id), "{} is no built-in extractor", policy.id);
        }
        assert!(of("no-such-extractor").is_none());
    }
}
