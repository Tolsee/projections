//! SARIF 2.1.0 for structural verification (`projections enforce --sarif`, and
//! `show --all --sarif` in the projection step), for GitHub code scanning and
//! other SARIF viewers.
//!
//! One run, whose tool is Projections at this CLI's version:
//! - **Rules:** one per rules-file rule, `<projection>/<rule>`, its default
//!   level from the rule's (`required` is `error`, `advisory` `warning`). The
//!   rules files' own problems have the [`TOOL_RULES`], whose IDs have no `/`,
//!   so they never collide with a projection's.
//! - **Results:** one per unexcepted violation, at the code its evidence cites
//!   (the violation's `location`) or else at its rule in the rules file.
//!   Excepted violations are accepted, so they aren't results. A rule that errs
//!   is an `error` and an inconclusive one a `note` (an `error` with
//!   `--strict`), at the rule; a stale or loose exception is an `error` at the
//!   exception; a projection whose rules couldn't be enforced an `error` at its
//!   rules file.
//! - **Fingerprints:** `partialFingerprints.primaryLocationLineHash`, the only
//!   one code scanning reads, hashes the result's rule and what identifies it
//!   ([`IDENTITY`], the keys an exception matches on), never its file, line or
//!   the line's text, so an alert stays the same alert while its file changes
//!   around it (code scanning tracks an alert per file, so a violation that
//!   moves to another file is a new alert there).
//!
//! At most [`MAX_RESULTS`] results, code scanning's limit for one run.

use projections_rules_yaml::Document;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

use super::{loose_advice, rejection, stale_advice};

/// The SARIF version written.
pub const VERSION: &str = "2.1.0";
/// The SARIF 2.1.0 schema's address, as `$schema`.
pub const SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";
/// The most results code scanning accepts in one run (it shows the first 5,000).
pub const MAX_RESULTS: usize = 25_000;

const TOOL: &str = "Projections";
const INFORMATION_URI: &str = "https://github.com/githubnext/projections";
const HELP_URI: &str = "https://github.com/githubnext/projections/blob/main/docs/guides/structural-verification.md";
/// The base a result's relative path resolves against: the repository's root.
const SOURCE_ROOT: &str = "%SRCROOT%";
/// Hexadecimal digits kept of a fingerprint's SHA-256.
const FINGERPRINT_DIGITS: usize = 32;
/// The keys that identify a violation: those an exception matches on.
pub const IDENTITY: [&str; 6] = ["from", "to", "entity", "field", "value", "members"];
/// An exception entry's fields that don't say which debt it records: its
/// reason and budget can change while it records the same one.
const NOT_IDENTITY: [&str; 2] = ["reason", "max"];

/// A rule for what a rules file itself gets wrong.
pub struct ToolRule {
    pub id: &'static str,
    pub description: &'static str,
}

/// An exception that matches no violation (or names items the extraction declares renamed).
pub const STALE_EXCEPTION: ToolRule = ToolRule {
    id: "stale-exception",
    description: "An exception matches no violation: remove it, or move it when its items were renamed.",
};
/// A budget above the violations it covers.
pub const LOOSE_EXCEPTION: ToolRule = ToolRule {
    id: "loose-exception",
    description: "A budget is above the violations it covers: lower it.",
};
/// Rules that couldn't be enforced: an invalid rules file, say.
pub const UNENFORCEABLE_RULES: ToolRule = ToolRule {
    id: "unenforceable-rules",
    description: "A projection's rules couldn't be enforced.",
};
/// Every tool rule. All fail enforcement, so all are `error`s.
pub const TOOL_RULES: [&ToolRule; 3] = [&STALE_EXCEPTION, &LOOSE_EXCEPTION, &UNENFORCEABLE_RULES];

/// One projection's part of the run.
pub enum Projection<'a> {
    /// Its verification document and the text of the rules file it enforced.
    Verified { verification: &'a Value, rules: &'a str },
    /// Why its rules, in the rules file at `path`, couldn't be enforced.
    Unenforceable { projection: String, path: String, message: String },
}

/// The SARIF level of a rule's violations, from its rules-file level.
fn violation_level(rule_level: &str) -> &'static str {
    if rule_level == "required" { "error" } else { "warning" }
}

/// The SARIF level of an inconclusive rule: a note, unless it fails (`--strict`).
fn inconclusive_level(enforcement: &str) -> &'static str {
    if enforcement == "fail" { "error" } else { "note" }
}

/// A place in the repository: a file and, when known, a 1-based line.
struct Location {
    path: String,
    line: Option<u64>,
}

/// A rules file, read for the lines its JSON pointers are on.
struct RulesFile(Option<Document>);

impl RulesFile {
    fn read(text: &str) -> Self {
        Self(projections_rules_yaml::parse(text).ok())
    }

    fn line(&self, pointer: &str) -> Option<u64> {
        let position = self.0.as_ref()?.positions.get(pointer)?;
        u64::try_from(position.line).ok()
    }

    /// What identifies the exception at `pointer`: its match condition.
    fn exception(&self, pointer: &str) -> Value {
        let Some(Value::Object(entry)) = self.0.as_ref().and_then(|document| document.value.pointer(pointer)) else {
            return json!({"pointer": pointer});
        };
        let condition: Map<String, Value> = entry
            .iter()
            .filter(|(key, _)| !NOT_IDENTITY.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        Value::Object(condition)
    }
}

/// A violation's identity: the keys it has of [`IDENTITY`].
pub fn identity(violation: &Value) -> Value {
    let keys: Map<String, Value> = IDENTITY
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), violation.get(*key)?.clone())))
        .collect();
    Value::Object(keys)
}

/// A result's fingerprint: its rule and identity, hashed in RFC 8785's
/// canonical JSON, so it is the same on every platform and in every key order.
pub fn fingerprint(rule: &str, identity: &Value) -> String {
    let subject = json!({"rule": rule, "identity": identity});
    let canonical = projections_engine::canonical(&subject).unwrap_or_else(|_| subject.to_string());
    let digest = Sha256::digest(canonical.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    hex[..FINGERPRINT_DIGITS].to_owned()
}

/// A repository-relative `/`-separated path as a relative URI reference:
/// everything but unreserved characters and `/` percent-encoded.
fn uri(path: &str) -> String {
    path.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[derive(Default)]
struct Run {
    rules: Vec<Value>,
    indexes: HashMap<String, usize>,
    results: Vec<Value>,
}

impl Sink for Run {
    fn rule(&mut self, id: &str, description: &str, level: &str) -> usize {
        if let Some(index) = self.indexes.get(id) {
            return *index;
        }
        let description = if description.trim().is_empty() { id } else { description };
        self.rules.push(json!({
            "id": id,
            "shortDescription": {"text": description},
            "helpUri": HELP_URI,
            "defaultConfiguration": {"level": level},
            "properties": {"problem.severity": level},
        }));
        self.indexes.insert(id.to_owned(), self.rules.len() - 1);
        self.rules.len() - 1
    }

    fn result(&mut self, rule: usize, level: &str, message: String, location: Location, identity: Value) {
        let id = self.rules[rule]["id"].as_str().unwrap_or_default().to_owned();
        let mut physical = json!({"artifactLocation": {"uri": uri(&location.path), "uriBaseId": SOURCE_ROOT}});
        if let Some(line) = location.line {
            physical["region"] = json!({"startLine": line});
        }
        self.results.push(json!({
            "ruleId": id,
            "ruleIndex": rule,
            "level": level,
            "message": {"text": message},
            "locations": [{"physicalLocation": physical}],
            "partialFingerprints": {"primaryLocationLineHash": fingerprint(&id, &identity)},
        }));
    }
}

/// Where a verification's findings go: a SARIF run's rules and results, or a host's problems.
trait Sink {
    /// The index of the rule `id`, added the first time.
    fn rule(&mut self, id: &str, description: &str, level: &str) -> usize;
    fn tool_rule(&mut self, rule: &ToolRule) -> usize {
        self.rule(rule.id, rule.description, "error")
    }
    fn result(&mut self, rule: usize, level: &str, message: String, location: Location, identity: Value);
}

/// What a verification finds, each a result of the SARIF log: every unexcepted violation, a rule that errs or is
/// inconclusive, and a stale or loose exception.
fn verified(sink: &mut impl Sink, verification: &Value, rules: &str) {
    let file = RulesFile::read(rules);
    let projection = verification["projection"].as_str().unwrap_or_default();
    let path = verification["rules"]["path"].as_str().unwrap_or_default();
    let at = |pointer: &str| Location {
        path: path.to_owned(),
        line: file.line(pointer),
    };
    for result in verification["results"].as_array().into_iter().flatten() {
        let text = |key: &str| result[key].as_str().unwrap_or_default();
        let id = format!("{projection}/{}", text("rule"));
        let level = violation_level(text("level"));
        let index = sink.rule(&id, text("description"), level);
        let unexcepted = result["violations"].as_array().into_iter().flatten();
        for violation in unexcepted.filter(|violation| violation.get("exception").is_none()) {
            let mut message = violation["message"].as_str().unwrap_or_default().to_owned();
            if let Some(rejection) = rejection(violation) {
                message = format!("{message} {rejection}");
            }
            let location = match violation["location"]["path"].as_str() {
                Some(cited) => Location {
                    path: cited.to_owned(),
                    line: violation["location"]["line"].as_u64(),
                },
                None => at(text("pointer")),
            };
            sink.result(index, level, message, location, identity(violation));
        }
        match text("outcome") {
            "error" => sink.result(
                index,
                "error",
                format!("The rule couldn't be evaluated: {}", text("error")),
                at(text("pointer")),
                json!({"outcome": "error"}),
            ),
            "inconclusive" => {
                let missing: Vec<&str> = result["missing"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                sink.result(
                    index,
                    inconclusive_level(text("enforcement")),
                    format!(
                        "Inconclusive: the extraction doesn't declare complete what the rule reads: {}.",
                        missing.join("; ")
                    ),
                    at(text("pointer")),
                    json!({"outcome": "inconclusive"}),
                );
            }
            _ => {}
        }
        for pointer in result["staleExceptions"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let stale = sink.tool_rule(&STALE_EXCEPTION);
            let identity = json!({"rule": id, "exception": file.exception(pointer)});
            sink.result(
                stale,
                "error",
                format!("{id}: {}", stale_advice(result, pointer)),
                at(pointer),
                identity,
            );
        }
        for pointer in result["looseExceptions"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let loose = sink.tool_rule(&LOOSE_EXCEPTION);
            let identity = json!({"rule": id, "exception": file.exception(pointer)});
            sink.result(loose, "error", format!("{id}: {}", loose_advice(pointer)), at(pointer), identity);
        }
    }
}

/// A host's problems, collected from a verification: each finding's rule, level and message, where SARIF puts them.
#[derive(Default)]
struct Problems {
    rules: Vec<String>,
    found: Vec<Value>,
}

impl Sink for Problems {
    fn rule(&mut self, id: &str, _description: &str, _level: &str) -> usize {
        if let Some(index) = self.rules.iter().position(|rule| rule == id) {
            return index;
        }
        self.rules.push(id.to_owned());
        self.rules.len() - 1
    }

    fn result(&mut self, rule: usize, level: &str, message: String, location: Location, _identity: Value) {
        let mut at = json!({"path": location.path});
        if let Some(line) = location.line {
            at["line"] = json!(line);
        }
        self.found
            .push(json!({"rule": self.rules[rule], "level": level, "message": message, "location": at}));
    }
}

/// What a verification finds, as an editor's problems (the VS Code extension's Problems): the SARIF log's results,
/// each `{rule, level, message, location: {path, line?}}`, its `level` SARIF's (`error`, `warning` or `note`) and its
/// `rule` `<projection>/<rule>` or a tool rule's ID. Excepted violations are accepted, so none is a problem.
pub fn problems(verification: &Value, rules: &str) -> Vec<Value> {
    let mut problems = Problems::default();
    verified(&mut problems, verification, rules);
    problems.found
}

/// The SARIF log of a structural verification, written by Projections `version`.
pub fn log(projections: &[Projection<'_>], version: &str) -> Value {
    let mut run = Run::default();
    for projection in projections {
        match projection {
            Projection::Verified { verification, rules } => verified(&mut run, verification, rules),
            Projection::Unenforceable { projection, path, message } => {
                let index = run.tool_rule(&UNENFORCEABLE_RULES);
                let location = Location {
                    path: path.clone(),
                    line: None,
                };
                let message = format!("The rules of {projection} couldn't be enforced: {message}");
                run.result(index, "error", message, location, json!({"projection": projection}));
            }
        }
    }
    let mut invocation = json!({"executionSuccessful": true});
    if run.results.len() > MAX_RESULTS {
        let omitted = run.results.len() - MAX_RESULTS;
        run.results.truncate(MAX_RESULTS);
        invocation["toolExecutionNotifications"] = json!([{
            "level": "warning",
            "message": {"text": format!("{omitted} more results were left out: code scanning accepts at most {MAX_RESULTS} in a run. projections enforce lists them all.")},
        }]);
    }
    json!({
        "$schema": SCHEMA,
        "version": VERSION,
        "runs": [{
            "tool": {"driver": {"name": TOOL, "version": version, "informationUri": INFORMATION_URI, "rules": run.rules}},
            "invocations": [invocation],
            "results": run.results,
        }],
    })
}

#[cfg(test)]
mod tests;
