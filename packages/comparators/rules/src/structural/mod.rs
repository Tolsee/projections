//! Structural rules: rules over one extraction, kept in a projection's
//! `<id>.rules.yaml` (format `projections.rules`), which the projection step
//! enforces. Each rule judges one extraction, never a comparison; what it
//! finds are violations, which the rule's enforcement level and its recorded
//! exceptions turn into a verdict for CI. See
//! `docs/design/proposals/verification-proposal.md` and
//! `docs/contracts/structural-rules.md`.
//!
//! The rules interpreter module (`rules.wasm`) exports this as
//! `projections_rules_enforce`, `projections_rules_record` and
//! `projections_rules_test`, so every host runs structural rules, and records
//! their exceptions, in the same sandbox as comparator rules.

mod cel;
mod evaluate;
mod except;
mod glob;
mod model;
mod read;
pub mod recording;
mod suite;

pub use evaluate::{Completeness, MAX_VIOLATIONS};
pub use except::Options;
pub use model::Recorded;
pub use read::FORMAT;
pub use suite::FORMAT as TESTS_FORMAT;

use crate::yaml;
use projections_engine::{Diagnostic, Extraction, Failure, fail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The verification document's format.
pub const VERIFICATION_FORMAT: &str = "projections.verification";

/// Whether `path` names a structural rules file: a projection folder's
/// `rules.yaml`, or the flat layout's `<id>.rules.yaml`, or either as `.yml`.
pub fn is_rules_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ["rules.yaml", "rules.yml"]
        .iter()
        .any(|file| name == *file || name.ends_with(&format!(".{file}")))
}

/// A structural rules file, read and checked.
pub struct Rules {
    file: model::RulesFile,
}

impl Rules {
    pub fn from_yaml(text: &str) -> Result<Rules, Failure> {
        let document = yaml::parse(text)?;
        Ok(Rules {
            file: read::read(&document)?,
        })
    }

    /// `sha256:` over `projections-rules\n` and the file's canonical form, so
    /// comments and layout don't change it.
    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"projections-rules\n");
        hasher.update(self.file.canonical.as_bytes());
        format!("sha256:{:x}", hasher.finalize())
    }

    /// The rules' ids, in the file's order.
    pub fn ids(&self) -> Vec<&str> {
        self.file.rules.iter().map(|rule| rule.id.as_str()).collect()
    }

    /// Enforces the rules against one extraction (validated first): the
    /// evaluated part of a verification document.
    pub fn enforce(&self, extraction: &Value, completeness: Completeness, options: Options) -> Result<Value, Failure> {
        Extraction::from_json(extraction, "/extraction")?;
        let mut verification = except::enforce(&self.file, extraction, completeness, options);
        verification["rulesDigest"] = json!(self.digest());
        Ok(verification)
    }

    /// Runs the rules' tests, the text of a `projections.rule-tests` file.
    pub fn test(&self, tests: &str) -> Result<Value, Failure> {
        let document = yaml::parse(tests)?;
        suite::run(&self.file, &document, None)
    }

    /// Runs only the cases at `only` (indices into the file's `cases`): the others are reported `skipped`, in their
    /// places, and the report says nothing of the rules' coverage (its `rules` is empty), which takes every case.
    pub fn test_cases(&self, tests: &str, only: &[usize]) -> Result<Value, Failure> {
        let document = yaml::parse(tests)?;
        suite::run(&self.file, &document, Some(only))
    }
}

fn diagnostics(failure: &Failure) -> Value {
    Value::Array(
        failure
            .iter()
            .map(|Diagnostic { code, path, message }| json!({"code": code, "path": path, "message": message}))
            .collect(),
    )
}

fn request(input: &[u8]) -> Result<Value, Failure> {
    if input.len() > crate::MAX_INPUT_BYTES {
        return Err(fail("input-size-limit", "", "Input exceeds 64 MiB"));
    }
    let raw = std::str::from_utf8(input).map_err(|_| fail("invalid-unicode", "", "Input must be valid UTF-8"))?;
    let request = projections_engine::parse_json(raw)?;
    if request["protocolVersion"].as_f64() != Some(0.0) {
        return Err(fail("unsupported-version", "/protocolVersion", "Expected protocolVersion 0"));
    }
    Ok(request)
}

fn rules_text(request: &Value) -> Result<&str, Failure> {
    request["rules"]
        .as_str()
        .ok_or_else(|| fail("invalid-input", "/rules", "Expected the rules file's text"))
}

/// Output of a call: the value, `{"diagnostics"}` when the rules file or its
/// tests don't load, or `{"error"}` for any other failure.
fn respond(result: Result<Value, (bool, Failure)>) -> Vec<u8> {
    let output = match result {
        Ok(value) => value,
        Err((true, failure)) => json!({"diagnostics": diagnostics(&failure)}),
        Err((false, failure)) => json!({"error": failure.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")}),
    };
    serde_json::to_vec(&output).expect("JSON values serialize")
}

fn completeness(request: &Value) -> Result<Completeness, Failure> {
    match request.get("completeness") {
        None | Some(Value::Null) => Ok(Completeness::default()),
        Some(value) => Completeness::parse(value).map_err(|message| fail("invalid-input", "/completeness", &message)),
    }
}

/// The extractor and identity version a request names, as `{id, version}`.
fn extractor(request: &Value) -> Option<Recorded> {
    match (request["extractor"]["id"].as_str(), request["extractor"]["version"].as_str()) {
        (Some(id), Some(version)) => Some(Recorded {
            extractor: id.to_owned(),
            version: version.to_owned(),
        }),
        _ => None,
    }
}

/// `projections_rules_enforce`: the input is
/// `{"protocolVersion": 0, "rules": "<YAML>", "extraction", "canonicalInputs"?, "strict"?, "completeness"?, "extractor"?: {id, version}}`,
/// the output `{"verification": {completenessDeclared, selectors, enforcement, results, rulesDigest}}`,
/// `{"diagnostics"}` or `{"error"}`.
pub fn enforce(input: &[u8]) -> Vec<u8> {
    respond((|| {
        let request = request(input).map_err(|failure| (false, failure))?;
        let rules = Rules::from_yaml(rules_text(&request).map_err(|failure| (false, failure))?).map_err(|failure| (true, failure))?;
        let completeness = completeness(&request).map_err(|failure| (false, failure))?;
        let extractor = extractor(&request);
        let options = Options {
            canonical_inputs: request["canonicalInputs"].as_bool().unwrap_or(false),
            strict: request["strict"].as_bool().unwrap_or(false),
            extractor,
        };
        let verification = rules
            .enforce(&request["extraction"], completeness, options)
            .map_err(|failure| (false, failure))?;
        Ok(json!({"verification": verification}))
    })())
}

/// `projections_rules_record`: the input is
/// `{"protocolVersion": 0, "rules": "<YAML>", "extraction", "canonicalInputs": true, "completeness"?, "extractor"?: {id, version}, "add"?}`,
/// the output `{"recording": {text, removed, moved, lowered, added, undecided}}` ([`recording::record`]),
/// `{"diagnostics"}` or `{"error"}`. Only an extraction made with the definition's canonical inputs is recorded from.
pub fn record(input: &[u8]) -> Vec<u8> {
    respond((|| {
        let request = request(input).map_err(|failure| (false, failure))?;
        let text = rules_text(&request).map_err(|failure| (false, failure))?;
        if request["canonicalInputs"] != true {
            return Err((
                false,
                fail(
                    "invalid-input",
                    "/canonicalInputs",
                    "Recording needs an extraction made with the definition's own inputs",
                ),
            ));
        }
        let completeness = completeness(&request).map_err(|failure| (false, failure))?;
        let extractor = extractor(&request);
        let recording = recording::record(
            text,
            &request["extraction"],
            completeness,
            extractor.as_ref(),
            request["add"] == true,
        )?;
        Ok(json!({"recording": recording.to_json()}))
    })())
}

/// `projections_rules_test`: the input is
/// `{"protocolVersion": 0, "rules": "<YAML>", "tests": "<YAML>"}`, the output
/// `{"report"}` (a `projections.rule-test-report`), `{"diagnostics", "file"}`,
/// where `file` says which file doesn't load (`rules` or `tests`), or `{"error"}`.
pub fn test(input: &[u8]) -> Vec<u8> {
    let invalid = |file: &str, failure: &Failure| json!({"diagnostics": diagnostics(failure), "file": file});
    respond((|| {
        let request = request(input).map_err(|failure| (false, failure))?;
        let rules = match Rules::from_yaml(rules_text(&request).map_err(|failure| (false, failure))?) {
            Ok(rules) => rules,
            Err(failure) => return Ok(invalid("rules", &failure)),
        };
        let tests = request["tests"]
            .as_str()
            .ok_or_else(|| (false, fail("invalid-input", "/tests", "Expected the tests file's text")))?;
        // `cases`, when given, the indices of the cases to run.
        let only = match &request["cases"] {
            Value::Null => None,
            Value::Array(items) => Some(
                items
                    .iter()
                    .map(|item| item.as_u64().map(|index| index as usize))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| (false, fail("invalid-input", "/cases", "Expected the indices of the cases to run")))?,
            ),
            _ => return Err((false, fail("invalid-input", "/cases", "Expected the indices of the cases to run"))),
        };
        let report = match &only {
            Some(only) => rules.test_cases(tests, only),
            None => rules.test(tests),
        };
        match report {
            Ok(report) => Ok(json!({"report": report})),
            Err(failure) => Ok(invalid("tests", &failure)),
        }
    })())
}
