//! Text for structural verification: a `projections.enforce` document, and a
//! verification document as one projection's part of it, unexcepted violations
//! first, as a person reading a failed step needs them.

use crate::colour::{Paint, Tone};
use serde_json::Value;

fn mark(enforcement: &str) -> &'static str {
    match enforcement {
        "pass" => "✓",
        "warn" => "!",
        _ => "✗",
    }
}

/// An enforcement's mark, in its colour.
fn marked(paint: Paint, enforcement: &str) -> String {
    paint.paint(Tone::of_enforcement(enforcement), mark(enforcement))
}

fn count(value: &Value) -> usize {
    value.as_array().map_or(0, Vec::len)
}

/// One projection's verification, as plain text.
pub fn verification(document: &Value) -> String {
    painted_verification(document, Paint::PLAIN)
}

/// One projection's verification, as text, its marks and enforcement coloured by `paint`.
pub fn painted_verification(document: &Value, paint: Paint) -> String {
    let enforcement = document["enforcement"].as_str().unwrap_or("fail");
    let mut text = format!(
        "{} {} ({}): {}\n",
        marked(paint, enforcement),
        document["projection"].as_str().unwrap_or_default(),
        document["rules"]["path"].as_str().unwrap_or_default(),
        paint.paint(
            Tone::of_enforcement(enforcement),
            document["enforcement"].as_str().unwrap_or_default()
        )
    );
    if let Some(message) = document["exceptions"]["message"].as_str() {
        text.push_str(&format!("  {} {message}\n", paint.paint(Tone::Warn, "!")));
    }
    if document["extraction"]["canonicalInputs"] == false {
        text.push_str("  Note: the extraction wasn't made with the definition's own inputs, so no exception is found stale or loose.\n");
    }
    for (name, selector) in document["selectors"].as_object().into_iter().flatten() {
        for glob in selector["unmatchedGlobs"].as_array().into_iter().flatten() {
            text.push_str(&format!(
                "  {} Selector `{name}`: `{}` {} matched nothing.\n",
                paint.paint(Tone::Warn, "!"),
                glob["field"].as_str().unwrap_or_default(),
                glob["glob"].as_str().unwrap_or_default()
            ));
        }
    }
    for result in document["results"].as_array().into_iter().flatten() {
        text.push_str(&rule(result, paint));
    }
    text
}

/// How an exception finding is counted in a rule's outcome: `1 stale exception`, `2 loose budgets`.
fn counted(count: usize, one: &str, many: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {many}")),
    }
}

/// What a rule found, in words that agree with its enforcement (the mark
/// beside them): its outcome, then each kind of exception finding that fails
/// it, counted. A rule nothing violates whose exception is stale reads
/// `1 stale exception`, never `pass`; one whose violations exceptions all
/// accept reads `excepted`, never `violation`. As `ruleOutcome` in
/// `@githubnext/projections-schemas` (src/verification.ts) words it.
pub fn rule_outcome(result: &Value) -> String {
    let moved = count(&result["movedExceptions"]);
    let findings: Vec<String> = [
        counted(
            count(&result["staleExceptions"]).saturating_sub(moved),
            "stale exception",
            "stale exceptions",
        ),
        counted(moved, "moved exception", "moved exceptions"),
        counted(count(&result["looseExceptions"]), "loose budget", "loose budgets"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let outcome = result["outcome"].as_str().unwrap_or_default();
    let word = match outcome {
        "pass" if !findings.is_empty() => None,
        "violation" if result["unexcepted"].as_u64() == Some(0) => Some("excepted"),
        _ => Some(outcome),
    };
    word.map(str::to_owned).into_iter().chain(findings).collect::<Vec<_>>().join(", ")
}

fn rule(result: &Value, paint: Paint) -> String {
    let violations = result["violations"].as_array().map(Vec::as_slice).unwrap_or_default();
    let enforcement = result["enforcement"].as_str().unwrap_or("fail");
    let mut summary = format!(
        "  {} {} [{}] {}",
        marked(paint, enforcement),
        result["rule"].as_str().unwrap_or_default(),
        result["level"].as_str().unwrap_or_default(),
        rule_outcome(result)
    );
    match result["outcome"].as_str() {
        Some("violation") => summary.push_str(&format!(
            ": {} unexcepted, {} excepted of {} selected",
            result["unexcepted"], result["excepted"], result["selected"]
        )),
        Some("error") => summary.push_str(&format!(": {}", result["error"].as_str().unwrap_or_default())),
        Some("inconclusive") => summary.push_str(&format!(
            ": {}",
            result["missing"]
                .as_array()
                .map(|missing| missing.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "))
                .unwrap_or_default()
        )),
        _ => summary.push_str(&format!(" ({} selected)", result["selected"])),
    }
    let mut text = format!("{summary}\n");
    let unexcepted = marked(paint, if result["enforcement"] == "fail" { "fail" } else { "warn" });
    for violation in violations.iter().filter(|violation| violation.get("exception").is_none()) {
        text.push_str(&format!(
            "      {unexcepted} {}\n",
            violation["message"].as_str().unwrap_or_default()
        ));
        if let Some(at) = located(violation) {
            text.push_str(&format!("        at {at}\n"));
        }
        if let Some(rejection) = rejection(violation) {
            text.push_str(&format!("        {rejection}\n"));
        }
    }
    let failed = marked(paint, "fail");
    for pointer in result["staleExceptions"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        text.push_str(&format!("      {failed} {}\n", stale_advice(result, pointer)));
    }
    for pointer in result["looseExceptions"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        text.push_str(&format!("      {failed} {}\n", loose_advice(pointer)));
    }
    for violation in violations.iter().filter(|violation| violation.get("exception").is_some()) {
        let line = format!(
            "· {} (excepted at {})",
            violation["message"].as_str().unwrap_or_default(),
            violation["exception"].as_str().unwrap_or_default()
        );
        text.push_str(&format!("      {}\n", paint.paint(Tone::Muted, &line)));
    }
    text
}

/// Where a violation is in the code (`path:line`, or `path`), when its evidence cites a file.
fn located(violation: &Value) -> Option<String> {
    let path = violation["location"]["path"].as_str()?;
    Some(match violation["location"]["line"].as_u64() {
        Some(line) => format!("{path}:{line}"),
        None => path.to_owned(),
    })
}

/// Why the exception that matched a violation didn't accept it, when one did.
pub fn rejection(violation: &Value) -> Option<String> {
    let rejected = violation.get("rejectedBy")?;
    Some(format!(
        "The entry at {} matches but doesn't accept it: {}.",
        rejected["exception"].as_str().unwrap_or_default(),
        rejected["why"].as_str().unwrap_or_default()
    ))
}

/// What to do about one of a rule's stale exceptions, at `pointer`: move it,
/// when it names items the extraction declares renamed, else remove it.
pub fn stale_advice(result: &Value, pointer: &str) -> String {
    let moved = result["movedExceptions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| entry["exception"] == pointer);
    match moved {
        Some(entry) => format!(
            "The exception at {pointer} names items the extraction declares renamed ({}); projections enforce --record moves it, keeping its reason.",
            entry["renames"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(old, new)| format!("{old} → {}", new.as_str().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        None => format!(
            "The exception at {pointer} matches no violation: the debt it recorded is gone, so remove it (projections enforce --record)."
        ),
    }
}

/// What to do about a loose budget, at `pointer`.
pub fn loose_advice(pointer: &str) -> String {
    format!("The budget at {pointer} is above the violations it covers: lower it (projections enforce --record).")
}

/// A batch result's verification (`show --all`), or why its rules couldn't be enforced, as text.
pub fn batch_item(result: &Value) -> String {
    let mut text = result.get("verification").map(verification).unwrap_or_default();
    for diagnostic in result["verificationDiagnostics"].as_array().into_iter().flatten() {
        text.push_str(&format!(
            "Structural rules couldn't be enforced: {}\n",
            diagnostic["message"].as_str().unwrap_or_default()
        ));
    }
    text
}

/// A `projections.enforce` document, as plain text.
pub fn enforce(document: &Value) -> String {
    painted_enforce(document, Paint::PLAIN)
}

/// A `projections.enforce` document, as text, its marks and enforcements coloured by `paint`.
pub fn painted_enforce(document: &Value, paint: Paint) -> String {
    let mut text = String::new();
    for projection in document["projections"].as_array().into_iter().flatten() {
        if let Some(error) = projection.get("error") {
            text.push_str(&format!(
                "{} {}: {}\n",
                marked(paint, "fail"),
                projection["projection"].as_str().unwrap_or_default(),
                error["message"].as_str().unwrap_or_default()
            ));
        } else {
            text.push_str(&painted_verification(projection, paint));
        }
    }
    let projections = count(&document["projections"]);
    let enforcement = document["enforcement"].as_str().unwrap_or_default();
    text.push_str(&format!(
        "\nStructural verification: {} ({projections} projection{})\n",
        paint.paint(Tone::of_enforcement(enforcement), enforcement),
        if projections == 1 { "" } else { "s" }
    ));
    text
}

/// The overall enforcement of several: `fail`, then `warn`, else `pass`.
pub fn overall(levels: &[&str]) -> &'static str {
    let mut overall = "pass";
    for level in levels {
        match *level {
            "fail" => return "fail",
            "warn" => overall = "warn",
            _ => {}
        }
    }
    overall
}

pub mod locations;
pub mod sarif;

#[cfg(test)]
mod tests;
