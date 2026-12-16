//! Failures as structured, actionable reports: what failed (a stable code),
//! where (engine diagnostics with JSON paths), the evidence (an extractor's
//! exit status and stderr) and what to do next. The CLI prints them as text or,
//! with `--json`, as a `projections.error` document; the Inspector shows the
//! same diagnostics.

use crate::runtime::{InvalidDefinition, InvalidInput, ProcessFailure, TrustRequired};
use serde_json::{Value, json};

/// How an error carrying the Engine's diagnostics starts, the diagnostics as JSON after it.
const ENGINE_REJECTED: &str = "Engine rejected input: ";

/// Engine diagnostics carried by an error (`Engine rejected input: [...]`),
/// normalized to `{severity, code, path, message, entityId?}`.
pub fn engine_diagnostics(error: &anyhow::Error) -> Option<Vec<Value>> {
    for cause in error.chain() {
        let Some(raw) = cause.to_string().strip_prefix(ENGINE_REJECTED).map(str::to_owned) else {
            continue;
        };
        let Ok(values) = serde_json::from_str::<Vec<Value>>(&raw) else {
            continue;
        };
        if values.is_empty()
            || !values
                .iter()
                .all(|value| ["code", "path", "message"].iter().all(|key| value[*key].is_string()))
        {
            continue;
        }
        return Some(
            values
                .into_iter()
                .map(|value| {
                    let mut normalized = json!({
                        "severity": if value["severity"] == "warning" { "warning" } else { "error" },
                        "code": value["code"], "path": value["path"], "message": value["message"],
                    });
                    if value["entityId"].is_string() {
                        normalized["entityId"] = value["entityId"].clone();
                    }
                    normalized
                })
                .collect(),
        );
    }
    None
}

/// The diagnostics an Inspector job reports for a failure.
pub fn error_diagnostics(error: &anyhow::Error) -> Vec<Value> {
    engine_diagnostics(error).unwrap_or_else(|| vec![crate::runtime::diagnostic(error)])
}

/// A failure report: `{code, message, hint?, diagnostics, stderr?}`.
pub fn report(error: &anyhow::Error) -> Value {
    let message = format!("{error:#}");
    if error.chain().any(|cause| cause.is::<TrustRequired>()) {
        return json!({
            "code": "TRUST_REQUIRED",
            "message": message,
            "hint": "This projection runs repository code. Review it, then add --trust.",
            "diagnostics": [],
        });
    }
    if let Some(invalid) = error.chain().find_map(|cause| cause.downcast_ref::<InvalidDefinition>()) {
        return json!({
            "code": "INVALID_DEFINITION",
            "message": format!("The definition file of projection {}, {}, is invalid", invalid.id(), invalid.path()),
            "hint": format!(
                "Fix the definition file: projections check -p {} checks the working tree's. No built-in or proposed definition stands in for a definition file that isn't valid.",
                invalid.id()
            ),
            "diagnostics": invalid.diagnostics(),
        });
    }
    if let Some(invalid) = error.chain().find_map(|cause| cause.downcast_ref::<InvalidInput>()) {
        let Some(diagnostics) = engine_diagnostics(error) else {
            return invalid_input(invalid, message, Vec::new());
        };
        // The Engine's diagnostics are listed on their own, not again as the JSON they came in.
        let said: Vec<String> = error
            .chain()
            .map(ToString::to_string)
            .filter(|cause| !cause.starts_with(ENGINE_REJECTED))
            .collect();
        return invalid_input(invalid, said.join(": "), diagnostics);
    }
    if let Some(failure) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<ProcessFailure>())
        .filter(|failure| !failure.is_git())
    {
        let hint = if failure.timed_out() {
            format!(
                "The extractor ran out of time. Raise execution.timeoutMs in its definition (30000 by default, longer for some built-in extractors, at most {}), or narrow what it reads with execution.scope.",
                crate::runtime::MAX_TIMEOUT_MS
            )
        } else {
            "The extractor failed; its stderr says why. Run it yourself with a request on stdin to debug (projections help authoring)."
                .to_owned()
        };
        // Why, when the extractor reported it; what the runner knows about the run either way.
        let message = match crate::runtime::reported_failure(error) {
            Some(reported) => format!("{}: {reported}", failure.message()),
            None => crate::runtime::with_circumstances(error, failure.message().to_owned()),
        };
        let mut report = json!({
            "code": "EXTRACTOR_FAILED",
            "message": message,
            "hint": hint,
            "diagnostics": [],
        });
        // Its start and end: all of it is in the log it names.
        let stderr = failure.stderr_shown(64 * 1024);
        if !stderr.is_empty() {
            report["stderr"] = json!(stderr);
        }
        return report;
    }
    if let Some(diagnostics) = engine_diagnostics(error) {
        let invalid_extraction = diagnostics
            .iter()
            .any(|diagnostic| diagnostic["path"].as_str().is_some_and(|path| path.starts_with('/')));
        return json!({
            "code": if invalid_extraction { "INVALID_EXTRACTION" } else { "INVALID_INPUT" },
            "message": message,
            "hint": "Fix what each diagnostic names (path is a JSON pointer into the extraction), then run again.",
            "diagnostics": diagnostics,
        });
    }
    json!({"code": "ERROR", "message": message, "diagnostics": []})
}

/// The report of a file a command can't use as its input: `INVALID_EXTRACTION` when it is extractor output the Engine
/// rejected (its diagnostics point into the extraction), else `INVALID_INPUT`.
fn invalid_input(invalid: &InvalidInput, message: String, diagnostics: Vec<Value>) -> Value {
    let code = if invalid.is_extractor_output() {
        "INVALID_EXTRACTION"
    } else {
        "INVALID_INPUT"
    };
    let hint = if diagnostics.is_empty() {
        "Pass the file projections show --output wrote, unchanged, or what the projection's extractor wrote to stdout, with -p naming the projection."
    } else {
        "Fix what each diagnostic names (path is a JSON pointer into the file), then run again."
    };
    json!({"code": code, "message": message, "hint": hint, "diagnostics": diagnostics})
}

/// A failure report as text for a terminal: the message, then diagnostics,
/// stderr and the hint.
pub fn text(report: &Value) -> String {
    let mut text = format!("projections: {}\n", report["message"].as_str().unwrap_or_default());
    for diagnostic in report["diagnostics"].as_array().into_iter().flatten() {
        text.push_str(&format!(
            "  {} {}{}: {}\n",
            diagnostic["severity"].as_str().unwrap_or("error"),
            diagnostic["code"].as_str().unwrap_or_default(),
            diagnostic_place(diagnostic),
            diagnostic["message"].as_str().unwrap_or_default()
        ));
    }
    if let Some(hint) = report["hint"].as_str() {
        text.push_str(&format!("hint: {hint}\n"));
    }
    text
}

/// Where a diagnostic is, for text: ` at <path>`, or for a definition file's
/// ` <pointer> at <file>:<line>:<column>`, so `<file>:<line>:<column>: <message>`
/// reads as a compiler's does; empty when it names nowhere.
fn diagnostic_place(diagnostic: &Value) -> String {
    let location = &diagnostic["location"];
    let place = match location["path"].as_str() {
        Some(file) => format!("{file}:{}:{}", location["line"], location["column"]),
        None => diagnostic["path"].as_str().unwrap_or_default().to_owned(),
    };
    let pointer = diagnostic["pointer"]
        .as_str()
        .map(|pointer| format!(" {pointer}"))
        .unwrap_or_default();
    if place.is_empty() {
        pointer
    } else {
        format!("{pointer} at {place}")
    }
}

/// The `projections.error` document `--json` prints for a failure.
pub fn document(report: Value) -> Value {
    json!({"format": "projections.error", "version": 0, "error": report})
}
