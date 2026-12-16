//! Rule tests (`<id>.rules.test.yaml`, format `projections.rule-tests`): each
//! case gives one extraction and what each rule must find in it. Cases
//! evaluate rules without their exceptions. Across its cases, every rule must
//! report a violation and have a conforming witness. A case whose items hold
//! empty `data` lists or objects must also find the same with those fields
//! absent, as many extractors write them ([`omitted`]).

mod omitted;
mod read;

use super::evaluate::{Evaluation, Outcome, Subject};
use super::model::{Body, MustSelect, Rule, RulesFile};
use crate::yaml::Document;
use projections_engine::{Extraction, Failure};
use read::read;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: &str = "projections.rule-tests";

fn canonical(value: &Value) -> String {
    projections_engine::canonical(value).unwrap_or_default()
}

/// Whether this evaluation witnesses the rule holding: it judged an item and
/// didn't report it, or for `never` and `no-cycles`, it passed with every
/// entity selector it names matching an entity.
fn witnesses(body: &Body, evaluation: &Evaluation) -> bool {
    match body {
        Body::Never { .. } => evaluation.outcome == Outcome::Pass && evaluation.ends_matched,
        Body::NoCycles { .. } => evaluation.outcome == Outcome::Pass && evaluation.ends_matched && evaluation.selected > 0,
        Body::SameValue { .. } => evaluation.conforming >= 2,
        Body::Must {
            select: MustSelect::Relationships(_),
            ..
        } => evaluation.conforming > 0 && evaluation.ends_matched,
        _ => evaluation.conforming > 0,
    }
}

/// Why a rule finds something else once the case's empty `data` fields are
/// left out, as extractors write them: its other outcome, and the violations
/// it no longer or newly reports; `None` when it finds the same outcome and
/// violations either way.
fn differs_when_omitted(rule: &Rule, written: &Evaluation, omitted: &Evaluation, fields: &[String]) -> Option<String> {
    let keys = |evaluation: &Evaluation| -> BTreeSet<String> {
        evaluation.violations.iter().map(|violation| canonical(&violation.keys)).collect()
    };
    let (was, now) = (keys(written), keys(omitted));
    if written.outcome == omitted.outcome && was == now {
        return None;
    }
    let mut differences = Vec::new();
    if written.outcome != omitted.outcome {
        let why = omitted.error.as_ref().map(|error| format!(": {error}")).unwrap_or_default();
        differences.push(format!(
            "the outcome is {}{why} rather than {}",
            omitted.outcome.name(),
            written.outcome.name()
        ));
    }
    differences.extend(was.difference(&now).map(|key| format!("it doesn't report {key}")));
    differences.extend(now.difference(&was).map(|key| format!("it also reports {key}")));
    Some(format!(
        "{}: with {} left out, as extractors that omit empty lists and objects write them, {}; read a field that may be absent with `has()` or an optional (`item.data.?tags.orValue([])`)",
        rule.id,
        omitted::describe(fields),
        differences.join("; "),
    ))
}

/// Runs a rules file's tests: a `projections.rule-test-report`.
pub fn run(file: &RulesFile, document: &Document, only: Option<&[usize]>) -> Result<Value, Failure> {
    let cases = read(document, file)?;
    let mut fires: BTreeMap<&str, bool> = file.rules.iter().map(|rule| (rule.id.as_str(), false)).collect();
    let mut witnessed = fires.clone();
    let mut reports = Vec::new();
    for (index, case) in cases.into_iter().enumerate() {
        if only.is_some_and(|only| !only.contains(&index)) {
            reports.push(json!({"name": case.name, "ok": true, "skipped": true, "failures": [], "found": {}}));
            continue;
        }
        let mut failures: Vec<String> = Vec::new();
        // What each rule the case expects something of found, so a host can show it beside what was expected.
        let mut found = serde_json::Map::new();
        if let Err(failure) = Extraction::from_json(&case.extraction, &format!("{}/extraction", case.path)) {
            failures.extend(failure.iter().map(|diagnostic| format!("The extraction is invalid: {diagnostic}")));
            reports.push(json!({"name": case.name, "ok": false, "failures": failures}));
            continue;
        }
        let subject = Subject::new(file, &case.extraction, case.completeness.clone());
        let omitted = omitted::omitting_empty(&case.extraction);
        let omitted_subject = omitted
            .as_ref()
            .map(|(extraction, _)| Subject::new(file, extraction, case.completeness.clone()));
        for rule in &file.rules {
            if case.rules.as_ref().is_some_and(|rules| !rules.contains(&rule.id)) {
                continue;
            }
            let evaluation = subject.evaluate(rule);
            if evaluation.outcome == Outcome::Violation {
                fires.insert(&rule.id, true);
            }
            if witnesses(&rule.body, &evaluation) {
                witnessed.insert(&rule.id, true);
            }
            if let (Some(omitted_subject), Some((_, fields))) = (&omitted_subject, &omitted) {
                failures.extend(differs_when_omitted(rule, &evaluation, &omitted_subject.evaluate(rule), fields));
            }
            let Some(expected) = case.expect.get(&rule.id) else { continue };
            let outcome = evaluation.outcome.name();
            let keys: Vec<Value> = evaluation.violations.iter().map(|violation| violation.keys.clone()).collect();
            found.insert(
                rule.id.clone(),
                json!({"outcome": outcome, "selected": evaluation.selected, "violations": keys}),
            );
            if expected["outcome"] != outcome {
                let why = match (&evaluation.error, evaluation.violations.first()) {
                    (Some(error), _) => format!(": {error}"),
                    (None, Some(violation)) => format!(", the first being: {}", violation.message),
                    (None, None) if !evaluation.gaps.is_empty() => format!(": {}", evaluation.gaps.join("; ")),
                    _ => String::new(),
                };
                failures.push(format!(
                    "{}: expected outcome {}, got {outcome} ({} violations){why}",
                    rule.id,
                    expected["outcome"],
                    evaluation.violations.len()
                ));
            }
            if let Some(selected) = expected.get("selected")
                && selected.as_u64() != Some(evaluation.selected as u64)
            {
                failures.push(format!("{}: expected {selected} selected, got {}", rule.id, evaluation.selected));
            }
            if let Some(Value::Array(listed)) = expected.get("violations") {
                let mut want: Vec<String> = listed.iter().map(canonical).collect();
                let mut got: Vec<String> = evaluation.violations.iter().map(|violation| canonical(&violation.keys)).collect();
                want.sort();
                got.sort();
                for missing in want.iter().filter(|key| !got.contains(key)) {
                    failures.push(format!("{}: expected violation {missing}, which the rule didn't report", rule.id));
                }
                for (key, violation) in evaluation
                    .violations
                    .iter()
                    .map(|violation| (canonical(&violation.keys), violation))
                {
                    if !want.contains(&key) {
                        failures.push(format!("{}: unexpected violation {key}: {}", rule.id, violation.message));
                    }
                }
            }
        }
        reports.push(json!({"name": case.name, "ok": failures.is_empty(), "failures": failures, "found": found}));
    }
    // Coverage takes every case: a run of some says nothing of it.
    let rules: Vec<Value> = file
        .rules
        .iter()
        .filter(|_| only.is_none())
        .map(|rule| {
            let mut problems = Vec::new();
            if !fires[rule.id.as_str()] {
                problems.push("No case shows the rule reporting a violation, so nothing shows it can fire".to_owned());
            }
            if !witnessed[rule.id.as_str()] {
                problems.push(match rule.body {
                    Body::Never { .. } | Body::NoCycles { .. } => "No case is a conforming witness: a passing case whose `from` and `to` each match an entity, with relationships the rule doesn't select".to_owned(),
                    _ => "No case is a conforming witness: an item the rule judges and doesn't report (an empty selection passes, but witnesses nothing)".to_owned(),
                });
            }
            json!({"rule": rule.id, "fires": fires[rule.id.as_str()], "witnessed": witnessed[rule.id.as_str()], "problems": problems})
        })
        .collect();
    let ok = reports.iter().all(|report| report["ok"] == true)
        && rules.iter().all(|rule| rule["problems"].as_array().is_some_and(Vec::is_empty));
    Ok(json!({"format": "projections.rule-test-report", "version": 0, "ok": ok, "cases": reports, "rules": rules}))
}
