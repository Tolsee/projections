//! Structural verification: enforcing a projection's rules (`rules.yaml` in its
//! folder) against its extraction, and running the rules' tests
//! (`rules.test.yaml`), and recording the rules' exceptions. The
//! rules interpreter module evaluates them in the comparator runtime's
//! sandbox; this assembles the verification document around what it returns.

use anyhow::{Context, Result, anyhow, bail};
use projections_comparator_runtime::{Limits, RULES_ENFORCE_EXPORT, RULES_RECORD_EXPORT, RULES_TEST_EXPORT};
use serde_json::{Map, Value, json};

use super::{Runner, definition_directories, revision::Revision};
use crate::{artifact, layout};

/// Largest rules or rule tests file.
const MAX_BYTES: usize = 1024 * 1024;

/// A projection's rules file, and its tests when it has them, as read from one revision.
#[derive(Clone, Debug)]
pub struct RulesSource {
    pub path: String,
    pub text: String,
    pub tests: Option<(String, String)>,
}

/// How a verification is run.
#[derive(Clone, Copy, Debug, Default)]
pub struct Verify {
    /// An inconclusive rule fails, rather than warns.
    pub strict: bool,
    /// Judge the exceptions as if recorded against this extraction's
    /// extractor, as recording them does.
    pub recording: bool,
}

/// Where a projection's rules file may be: `rules.yaml` (or `.yml`) in its
/// folder, or, in the deprecated flat layout, `<id>.rules.yaml` beside its definition.
pub fn rules_paths(id: &str) -> Vec<String> {
    candidates(id).into_iter().filter(|path| !layout::is_rule_tests(path)).collect()
}

/// Whether `path` is one of the files a projection's rules or rule tests may be.
pub fn may_hold_rules(id: &str, path: &str) -> bool {
    candidates(id).iter().any(|candidate| candidate == path)
}

fn candidates(id: &str) -> Vec<String> {
    definition_directories()
        .into_iter()
        .flat_map(|directory| layout::rules_candidates(&directory, id))
        .collect()
}

impl Runner {
    /// The rules a projection has at `reference`: its folder's `rules.yaml`,
    /// and `rules.test.yaml` when it has tests (or the flat layout's
    /// `<id>.rules.yaml` and `<id>.rules.test.yaml`).
    pub fn rules_source(&self, reference: &str, id: &str) -> Result<Option<RulesSource>> {
        let paths = candidates(id);
        let revision = self.capture_paths(reference, Some(&paths))?;
        self.rules_source_in(&revision, id)
    }

    /// The rules each of `ids` has at `reference`, as [`Runner::rules_source`] reads them, from one capture of
    /// every one's candidate paths (one working-tree scan, however many projections), or why each can't be read.
    pub fn rules_sources(&self, reference: &str, ids: &[String]) -> Result<Vec<(String, Result<Option<RulesSource>>)>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let paths: Vec<String> = ids.iter().flat_map(|id| candidates(id)).collect();
        let revision = self.capture_paths(reference, Some(&paths))?;
        Ok(ids.iter().map(|id| (id.clone(), self.rules_source_in(&revision, id))).collect())
    }

    /// The rules each selected projection has, or why they can't be read: a
    /// projection whose rules file can't be read fails on its own, and the others
    /// are still enforced.
    pub fn rules_selected(&self, reference: &str, ids: Vec<String>) -> Result<Vec<(String, Result<RulesSource>)>> {
        let read = |read: Result<Option<RulesSource>>| match read {
            Ok(source) => Ok(source.map(Ok)),
            Err(error) if UnreadableRules::path(&error).is_some() => Ok(Some(Err(error))),
            Err(error) => Err(error),
        };
        if ids.is_empty() {
            let mut all = Vec::new();
            for definition in self.discover(reference)? {
                all.push(definition["id"].as_str().context("Missing ID")?.to_owned());
            }
            let mut found = Vec::new();
            for (id, source) in self.rules_sources(reference, &all)? {
                if let Some(source) = read(source)? {
                    found.push((id, source));
                }
            }
            return Ok(found);
        }
        self.rules_sources(reference, &ids)?
            .into_iter()
            .map(|(id, source)| {
                let source = read(source)?.with_context(|| {
                    format!("Projection {id} has no rules: write them in .github/projections/{id}/rules.yaml, beside its definition")
                })?;
                Ok((id, source))
            })
            .collect()
    }

    /// Extracts one revision as [`Runner::show`] does, and reads the rules
    /// `rules_id` has in the revision whose definition extracted it. Each
    /// revision is captured once, so a ref that moves meanwhile (a commit
    /// landing during a long extraction) never pairs the extraction with
    /// another commit's rules.
    pub fn show_with_rules(
        &self,
        id: &str,
        reference: &str,
        definition_reference: Option<&str>,
        rules_id: &str,
    ) -> Result<(Value, Result<Option<RulesSource>>)> {
        let examined = self.capture(reference)?;
        let other = match definition_reference {
            Some(other) if other != reference => Some(self.capture(other)?),
            _ => None,
        };
        let program = other.as_ref().unwrap_or(&examined);
        let document = self.show_from(&examined, program, id)?;
        Ok((document, self.rules_source_in(program, rules_id)))
    }

    /// The rules `id` has in `revision`, or, when they can't be read, an
    /// [`UnreadableRules`] that says which file.
    pub(super) fn rules_source_in(&self, revision: &Revision, id: &str) -> Result<Option<RulesSource>> {
        let present: Vec<String> = candidates(id).into_iter().filter(|path| revision.files.contains(path)).collect();
        let (tests, rules): (Vec<&String>, Vec<&String>) = present.iter().partition(|path| layout::is_rule_tests(path));
        // A rules file's path, from a rules or tests file's.
        let rules_path = |path: &str| layout::rules_for_tests(path);
        if rules.len() > 1 || tests.len() > 1 {
            let path = rules.first().or(tests.first()).map_or_else(String::new, |path| rules_path(path));
            let files = present.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            return Err(UnreadableRules::at(
                &path,
                anyhow!(
                    "Projection {id} has more than one rules or rule tests file ({files}): keep one of each, as rules.yaml and rules.test.yaml in its folder"
                ),
            ));
        }
        let flat: Vec<(String, String)> = definition_directories()
            .iter()
            .flat_map(|directory| {
                present
                    .iter()
                    .filter(|path| layout::is_flat_rules(directory, id, path))
                    .map(|path| (path.clone(), layout::folder_rules(directory, id, path)))
            })
            .collect();
        layout::warn_flat(&self.repo, &flat);
        let read = |path: &String| -> Result<String> {
            if !revision.is_regular(path) {
                bail!("{path} must be a regular file");
            }
            String::from_utf8(self.read_file(revision, path, MAX_BYTES)?).with_context(|| format!("{path} is not UTF-8"))
        };
        let Some(path) = rules.first() else {
            if let Some(tests) = tests.first() {
                let path = rules_path(tests);
                return Err(UnreadableRules::at(
                    &path,
                    anyhow!("{tests} tests rules that don't exist: write {path} beside it"),
                ));
            }
            return Ok(None);
        };
        let unreadable = |error| UnreadableRules::at(path, error);
        Ok(Some(RulesSource {
            path: (*path).clone(),
            text: read(path).map_err(unreadable)?,
            tests: tests
                .first()
                .map(|tests| Ok::<_, anyhow::Error>(((*tests).clone(), read(tests).map_err(unreadable)?)))
                .transpose()?,
        }))
    }
}

/// A projection's rules that couldn't be read (two rules files, tests without
/// rules, a symlink or a file that isn't UTF-8), and the rules file it is about,
/// so the failure is reported there.
#[derive(Debug)]
pub struct UnreadableRules {
    pub path: String,
    error: anyhow::Error,
}

impl UnreadableRules {
    fn at(path: &str, error: anyhow::Error) -> anyhow::Error {
        anyhow::Error::new(Self {
            path: path.to_owned(),
            error,
        })
    }

    /// The rules file `error` is about, when it is an [`UnreadableRules`].
    pub fn path(error: &anyhow::Error) -> Option<&str> {
        error.downcast_ref::<Self>().map(|unreadable| unreadable.path.as_str())
    }
}

impl std::fmt::Display for UnreadableRules {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:#}", self.error)
    }
}

impl std::error::Error for UnreadableRules {}

/// A rules or rule tests file that doesn't load: which file, and the interpreter's diagnostics, each its message
/// (which begins `Line N, column M: ` when it has a place) and the JSON pointer it is about.
#[derive(Debug)]
pub struct InvalidRules {
    pub path: String,
    pub diagnostics: Vec<(String, String)>,
}

impl InvalidRules {
    /// The file and diagnostics `error` is about, when it is an [`InvalidRules`].
    pub fn of(error: &anyhow::Error) -> Option<&Self> {
        error.downcast_ref::<Self>()
    }
}

impl std::fmt::Display for InvalidRules {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lines: Vec<String> = self
            .diagnostics
            .iter()
            .map(|(message, pointer)| {
                if pointer.is_empty() {
                    message.clone()
                } else {
                    format!("{message} ({pointer})")
                }
            })
            .collect();
        write!(formatter, "{} is invalid:\n  {}", self.path, lines.join("\n  "))
    }
}

impl std::error::Error for InvalidRules {}

/// Calls one of the interpreter's structural rules entry points on the rules file at `path` (and, for its tests, the
/// tests file at `tests`): a file that doesn't load is an [`InvalidRules`] naming it.
fn call(export: &'static str, input: &Value, path: &str, tests: Option<&str>) -> Result<Map<String, Value>> {
    let done = if export == RULES_RECORD_EXPORT { "recorded" } else { "evaluated" };
    let named = tests.unwrap_or(path);
    let mut output = artifact::rules_interpreter()?
        .structural(export, input, &Limits::rules())
        .map_err(|error| anyhow::anyhow!("{named} couldn't be {done} ({}): {error}", error.code()))?;
    if let Some(Value::Array(diagnostics)) = output.remove("diagnostics") {
        let file = match (output.get("file").and_then(Value::as_str), tests) {
            (Some("tests"), Some(tests)) => tests,
            (Some("rules"), _) => path,
            _ => named,
        };
        let text = |diagnostic: &Value, key: &str| diagnostic[key].as_str().unwrap_or_default().to_owned();
        return Err(anyhow::Error::new(InvalidRules {
            path: file.to_owned(),
            diagnostics: diagnostics
                .iter()
                .map(|diagnostic| (text(diagnostic, "message"), text(diagnostic, "path")))
                .collect(),
        }));
    }
    Ok(output)
}

/// Whether an extraction document was made with the definition's own inputs:
/// extracted by the runner, not supplied.
pub fn canonical_inputs(document: &Value) -> bool {
    document["provenance"]["reproducibility"] != "unknown"
}

/// Enforces a projection's rules against its saved extraction document: the
/// verification document (`projections.verification`).
pub fn verify(id: &str, source: &RulesSource, document: &Value, options: Verify) -> Result<Value> {
    let provenance = &document["provenance"];
    let extractor = &provenance["extractor"];
    let mut input = json!({
        "protocolVersion": 0,
        "rules": source.text,
        "extraction": document["extraction"],
        "canonicalInputs": canonical_inputs(document),
        "strict": options.strict,
    });
    if !options.recording && extractor["version"] != "unversioned" {
        input["extractor"] = json!({"id": extractor["id"], "version": extractor["version"]});
    }
    let mut output = call(RULES_ENFORCE_EXPORT, &input, &source.path, None)?;
    let mut evaluated = output
        .remove("verification")
        .context("The rules interpreter returned no verification")?;
    let revision = &provenance["revision"];
    Ok(json!({
        "format": "projections.verification",
        "version": 0,
        "projection": id,
        "revision": if revision["kind"] == "commit" { revision["commit"].clone() } else { Value::Null },
        "extraction": {
            "digest": document["digest"],
            "inputs": provenance["definition"].get("inputs").cloned().unwrap_or_else(|| json!({})),
            "canonicalInputs": input["canonicalInputs"],
            "completenessDeclared": evaluated["completenessDeclared"].take(),
        },
        "rules": {"path": source.path, "digest": evaluated["rulesDigest"].take()},
        "exceptions": evaluated["exceptions"].take(),
        "selectors": evaluated["selectors"].take(),
        "enforcement": evaluated["enforcement"].take(),
        "results": evaluated["results"].take(),
    }))
}

/// Records a projection's rules file from its extraction, which must have been
/// made with the definition's own inputs: the rewritten text and what changed
/// (`{text, removed, moved, lowered, added, undecided}`). The interpreter
/// decides every change from its own judgement of the exceptions, so enforcing
/// the rewritten file against the same extraction accepts what it recorded.
pub fn record(source: &RulesSource, document: &Value, add: bool) -> Result<Value> {
    if !canonical_inputs(document) {
        bail!("--record needs an extraction made with the definition's own inputs");
    }
    let extractor = &document["provenance"]["extractor"];
    let mut input = json!({
        "protocolVersion": 0,
        "rules": source.text,
        "extraction": document["extraction"],
        "canonicalInputs": true,
        "add": add,
    });
    if extractor["id"].is_string() && extractor["version"].is_string() && extractor["version"] != "unversioned" {
        input["extractor"] = json!({"id": extractor["id"], "version": extractor["version"]});
    }
    call(RULES_RECORD_EXPORT, &input, &source.path, None)?
        .remove("recording")
        .context("The rules interpreter returned no recording")
}

/// Runs a projection's rule tests: a `projections.rule-test-report`.
pub fn test(source: &RulesSource, only: Option<&[usize]>) -> Result<Option<Value>> {
    let Some((path, tests)) = &source.tests else {
        return Ok(None);
    };
    let mut input = json!({"protocolVersion": 0, "rules": source.text, "tests": tests});
    // Only these cases, by index: the interpreter runs no others, and says nothing of coverage.
    if let Some(only) = only {
        input["cases"] = json!(only);
    }
    let mut output = call(RULES_TEST_EXPORT, &input, &source.path, Some(path))?;
    output
        .remove("report")
        .context("The rules interpreter returned no report")
        .map(Some)
}
