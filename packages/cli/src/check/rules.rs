//! A projection's structural rules in its check: their tests, and enforcing
//! them on the working tree's extraction.

use super::{failed, step};
use crate::runtime::{self, Runner, Verify};
use serde_json::{Value, json};

const TESTS: (&str, &str) = ("rule-tests", "Rule tests");
const RULES: (&str, &str) = ("rules", "Structural rules");

/// The rule tests and structural rules steps of a projection with a rules file; none without one.
pub(super) fn steps(runner: &Runner, id: &str, extraction: Option<&Value>, narrowed: Option<&str>) -> Vec<Value> {
    let source = match runner.rules_source("working-tree", id) {
        Ok(Some(source)) => source,
        Ok(None) => return Vec::new(),
        Err(error) => {
            let mut value = failed(RULES.0, RULES.1, &error);
            let path = runtime::UnreadableRules::path(&error).unwrap_or_default().to_owned();
            value["problems"] = json!(crate::rules_api::unenforceable(&error, &path, &[]));
            return vec![value];
        }
    };
    if let Some(reason) = narrowed {
        return vec![step(TESTS.0, TESTS.1, "skip", reason), step(RULES.0, RULES.1, "skip", reason)];
    }
    vec![tests(&source), enforce(runner, id, &source, extraction)]
}

fn tests(source: &runtime::RulesSource) -> Value {
    let report = match runtime::test_rules(source, None) {
        Ok(Some(report)) => report,
        Ok(None) => {
            let path = crate::layout::tests_for_rules(&source.path);
            let mut value = step(
                TESTS.0,
                TESTS.1,
                "warn",
                format!("No rule tests: write {path}, with a case for each rule that fires and one that conforms"),
            );
            value["file"] = json!(path);
            return value;
        }
        Err(error) => {
            let mut value = failed(TESTS.0, TESTS.1, &error);
            // A rules file that doesn't load is the rules step's problem; a tests file that doesn't is this one's.
            if let Some((path, text)) = source
                .tests
                .as_ref()
                .filter(|(path, _)| runtime::InvalidRules::of(&error).is_some_and(|invalid| &invalid.path == path))
            {
                value["problems"] = json!(crate::rules_api::unenforceable(&error, path, &[(path.as_str(), text.as_str())]));
            }
            return value;
        }
    };
    let cases = report["cases"].as_array().map_or(0, Vec::len);
    let mut details: Vec<String> = Vec::new();
    for case in report["cases"].as_array().into_iter().flatten() {
        for failure in case["failures"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            details.push(format!("{}: {failure}", case["name"].as_str().unwrap_or_default()));
        }
    }
    for rule in report["rules"].as_array().into_iter().flatten() {
        for problem in rule["problems"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            details.push(format!("{}: {problem}", rule["rule"].as_str().unwrap_or_default()));
        }
    }
    let mut value = if report["ok"] == true {
        step(
            TESTS.0,
            TESTS.1,
            "pass",
            format!("{cases} cases pass, and every rule fires and has a conforming witness"),
        )
    } else {
        step(TESTS.0, TESTS.1, "fail", format!("{} problems in {cases} cases", details.len()))
    };
    if !details.is_empty() {
        value["details"] = json!(details);
    }
    value["file"] = json!(source.tests.as_ref().map(|(path, _)| path.clone()));
    value
}

fn enforce(runner: &Runner, id: &str, source: &runtime::RulesSource, extraction: Option<&Value>) -> Value {
    let Some(document) = extraction else {
        return step(RULES.0, RULES.1, "skip", "Nothing extracted to judge");
    };
    let mut verification = match runtime::verify(id, source, document, Verify::default()) {
        Ok(verification) => verification,
        Err(error) => {
            let mut value = failed(RULES.0, RULES.1, &error);
            value["problems"] = json!(crate::rules_api::unenforceable(
                &error,
                &source.path,
                &[(source.path.as_str(), source.text.as_str())]
            ));
            return value;
        }
    };
    // Each violation at the code its evidence cites, for an editor's problems; a file that can't be read leaves none.
    let _ = runner.locate(document, &mut verification);
    let results = verification["results"].as_array().map(Vec::as_slice).unwrap_or_default();
    let count = |enforcement: &str| results.iter().filter(|result| result["enforcement"] == enforcement).count();
    let enforcement = verification["enforcement"].as_str().unwrap_or("fail");
    let message = format!(
        "{} rules: {} pass, {} warn, {} fail (projections enforce -p {id} explains each)",
        results.len(),
        count("pass"),
        count("warn"),
        count("fail")
    );
    let details: Vec<String> = crate::verification::verification(&verification)
        .lines()
        .skip(1)
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.starts_with('✓') && !line.starts_with('·'))
        .collect();
    let mut value = step(RULES.0, RULES.1, enforcement, message);
    if !details.is_empty() {
        value["details"] = json!(details);
    }
    value["problems"] = json!(crate::verification::sarif::problems(&verification, &source.text));
    value["verification"] = verification;
    value
}
