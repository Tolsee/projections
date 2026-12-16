//! Rule tests for editors' test views: every projection's `rules.test.yaml`
//! with its cases at their lines, and a run's results, each failure at the
//! expectation it is about with what was expected and what the rule found.

use super::located::{Positions, diagnostics, location};
use crate::layout;
use crate::runtime::{self, InvalidRules, RulesSource, Runner, UnreadableRules};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::time::Instant;

/// A projection's rule tests: its rules and tests files, and their text, or why they can't be read.
struct Found {
    projection: String,
    rules: String,
    tests: String,
    source: std::result::Result<RulesSource, String>,
}

/// Every defined projection's rule tests in the working tree that `wanted` keeps: those with a tests file, and those
/// whose rules files can't be read (tests without rules, say), so the view says why; and each such projection's rules
/// file, tested or not. The working tree is scanned once for them all.
fn found(runner: &Runner, wanted: impl Fn(&str) -> bool) -> Result<(Vec<Found>, Vec<Value>)> {
    let root = runner.repository_root()?;
    // A repository without commits has no definitions to read yet.
    if runner.resolve(&root, "HEAD").is_err() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut ids = Vec::new();
    for definition in runner.discover("working-tree")? {
        let id = definition["id"].as_str().context("Missing ID")?;
        if wanted(id) {
            ids.push(id.to_owned());
        }
    }
    let mut found = Vec::new();
    let mut rules = Vec::new();
    for (id, source) in runner.rules_sources("working-tree", &ids)? {
        match source {
            Ok(Some(source)) => {
                rules.push(json!({"projection": id, "path": source.path}));
                if let Some((tests, _)) = &source.tests {
                    found.push(Found {
                        projection: id,
                        rules: source.path.clone(),
                        tests: tests.clone(),
                        source: Ok(source),
                    });
                }
            }
            Ok(None) => {}
            Err(error) => {
                let Some(path) = UnreadableRules::path(&error).map(str::to_owned) else {
                    return Err(error);
                };
                rules.push(json!({"projection": id, "path": path}));
                found.push(Found {
                    projection: id,
                    tests: layout::tests_for_rules(&path),
                    rules: path,
                    source: Err(format!("{error:#}")),
                });
            }
        }
    }
    Ok((found, rules))
}

/// One problem at the start of a file.
fn at_start(path: &str, message: &str) -> Value {
    json!({"message": message, "pointer": "", "location": location(path, (1, 1))})
}

/// A tests file's cases (`{id, name, location}`, its ID its name, made unique), or why it doesn't parse.
fn cases(found: &Found) -> std::result::Result<(Vec<Value>, Positions), Vec<Value>> {
    let text = match &found.source {
        Ok(source) => source.tests.as_ref().map(|(_, text)| text.as_str()),
        Err(message) => return Err(vec![at_start(&found.tests, message)]),
    };
    let parsed = text.map(projections_rules_yaml::parse).transpose().map_err(|failure| {
        let invalid = InvalidRules {
            path: found.tests.clone(),
            diagnostics: failure
                .into_iter()
                .map(|diagnostic| (diagnostic.message, diagnostic.path))
                .collect(),
        };
        diagnostics(&invalid, None)
    })?;
    let positions = Positions::read(text);
    let mut listed: Vec<Value> = Vec::new();
    let entries = parsed.as_ref().and_then(|document| document.value["cases"].as_array());
    for (index, case) in entries.into_iter().flatten().enumerate() {
        let name = case["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .map_or_else(|| format!("case {}", index + 1), str::to_owned);
        let taken = |id: &str| listed.iter().any(|item| item["id"] == id);
        let mut id = name.clone();
        let mut copy = 1;
        while taken(&id) {
            copy += 1;
            id = format!("{name} ({copy})");
        }
        listed.push(json!({"id": id, "name": name, "index": index,
            "location": location(&found.tests, positions.at(&format!("/cases/{index}")))}));
    }
    Ok((listed, positions))
}

/// `GET /api/rule-tests`: every projection's rule tests file and its cases, parsed but not run, and every
/// projection's rules file (`rules`: `{projection, path}`), so a view lists its Rules check before it has run.
pub fn list(runner: &Runner) -> Result<Value> {
    let (found, rules) = found(runner, |_| true)?;
    let files: Vec<Value> = found
        .iter()
        .map(|found| {
            let (cases, diagnostics) = match cases(found) {
                Ok((cases, _)) => (cases, Vec::new()),
                Err(diagnostics) => (Vec::new(), diagnostics),
            };
            json!({"path": found.tests, "rules": found.rules, "projections": [found.projection],
                "cases": cases, "diagnostics": diagnostics})
        })
        .collect();
    Ok(json!({"files": files, "rules": rules}))
}

/// What `POST /api/rule-tests/run` runs.
pub struct RunRequest {
    pub path: Option<String>,
    pub cases: Option<Vec<String>>,
    pub projection: Option<String>,
}

impl RunRequest {
    pub fn parse(body: &Value) -> Result<Self> {
        let fields = body.as_object().context("The body must be an object")?;
        if fields.contains_key("update") {
            bail!("Rule tests have no snapshots to update");
        }
        if let Some(key) = fields.keys().find(|key| !["path", "cases", "projection"].contains(&key.as_str())) {
            bail!("Unknown field {key}: expected path, cases or projection");
        }
        let text = |key: &str| -> Result<Option<String>> {
            match fields.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
                Some(_) => bail!("{key} must be a non-empty string"),
            }
        };
        let cases = match fields.get("cases") {
            None | Some(Value::Null) => None,
            Some(Value::Array(items)) => Some(
                items
                    .iter()
                    .map(|item| item.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .context("cases must be a list of case IDs")?,
            ),
            Some(_) => bail!("cases must be a list of case IDs"),
        };
        let request = Self {
            path: text("path")?,
            cases,
            projection: text("projection")?,
        };
        ensure!(
            request.cases.is_none() || request.path.is_some(),
            "cases selects cases of one test file: give its path"
        );
        Ok(request)
    }
}

/// What a rule found, shaped like what the case expects of it: its outcome, `selected` when the case gives it, and
/// its violations' keys when the case lists them or it reports some, those the case lists first, in its order.
fn found_like(expected: &Value, found: &Value) -> Value {
    let mut actual = json!({"outcome": found["outcome"]});
    if expected.get("selected").is_some() {
        actual["selected"] = found["selected"].clone();
    }
    let reported: Vec<Value> = found["violations"].as_array().cloned().unwrap_or_default();
    if expected.get("violations").is_some() || !reported.is_empty() {
        // A value's canonical JSON, to match keys whatever their order; its plain JSON should that ever fail.
        let canonical = |value: &Value| projections_engine::canonical(value).unwrap_or_else(|_| value.to_string());
        let listed: Vec<String> = expected["violations"].as_array().into_iter().flatten().map(canonical).collect();
        let mut ordered: Vec<Value> = listed
            .iter()
            .filter_map(|key| reported.iter().find(|violation| canonical(violation) == *key).cloned())
            .collect();
        let mut rest: Vec<Value> = reported
            .into_iter()
            .filter(|violation| !listed.contains(&canonical(violation)))
            .collect();
        rest.sort_by_key(canonical);
        ordered.extend(rest);
        actual["violations"] = json!(ordered);
    }
    actual
}

/// A value as indented JSON, for a diff; its plain JSON should that ever fail.
fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// A case's failures, each at the expectation it is about: those of one rule the case expects something of
/// together, with the expectation and what the rule found when they differ; the others at the case.
fn failures(found: &Found, positions: &Positions, index: usize, report: &Value) -> Vec<Value> {
    let case_pointer = format!("/cases/{index}");
    let expect = positions
        .document()
        .and_then(|document| document.value.pointer(&format!("{case_pointer}/expect")))
        .and_then(Value::as_object);
    let mut grouped: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for message in report["failures"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let rule = expect.and_then(|expect| expect.keys().find(|rule| message.starts_with(&format!("{rule}: "))).cloned());
        match grouped.iter_mut().find(|(group, _)| rule.is_some() && *group == rule) {
            Some((_, messages)) => messages.push(message.to_owned()),
            None => grouped.push((rule, vec![message.to_owned()])),
        }
    }
    grouped
        .into_iter()
        .map(|(rule, messages)| {
            let message = messages.join("\n");
            let Some(rule) = rule else {
                let pointer = if message.starts_with("The extraction is invalid") {
                    format!("{case_pointer}/extraction")
                } else {
                    case_pointer.clone()
                };
                return json!({"message": message, "location": location(&found.tests, positions.at(&pointer))});
            };
            let pointer = projections_engine::pointer(&format!("{case_pointer}/expect"), &rule);
            let mut failure = json!({"rule": rule, "message": message,
                "location": location(&found.tests, positions.at(&format!("{pointer}/outcome")))});
            let expected = &expect.map_or(Value::Null, |expect| expect[&rule].clone());
            if let Some(reported) = report["found"].get(&rule) {
                let actual = found_like(expected, reported);
                if actual != *expected {
                    failure["expected"] = json!(pretty(expected));
                    failure["actual"] = json!(pretty(&actual));
                }
            }
            failure
        })
        .collect()
}

/// Runs one projection's rule tests: each chosen case's outcome, the rules that never fire or have no conforming
/// witness at their place in the rules file, or the diagnostics of a file that doesn't load.
fn run_found(found: &Found, chosen: Option<&[String]>) -> Value {
    let started = Instant::now();
    let mut result = json!({"path": found.tests, "rules": found.rules, "projection": found.projection,
        "diagnostics": [], "cases": [], "coverage": []});
    let (listed, positions) = match cases(found) {
        Ok(parsed) => parsed,
        Err(diagnostics) => {
            result["diagnostics"] = json!(diagnostics);
            return result;
        }
    };
    if let Some(unknown) = chosen
        .into_iter()
        .flatten()
        .find(|id| !listed.iter().any(|case| case["id"] == id.as_str()))
    {
        result["diagnostics"] = json!([at_start(&found.tests, &format!("{} has no case named {unknown}", found.tests))]);
        return result;
    }
    let Ok(source) = &found.source else { return result };
    // A run of chosen cases runs only those, so one case's outcome never depends on another's cost.
    let only: Option<Vec<usize>> = chosen.map(|chosen| {
        listed
            .iter()
            .filter(|case| chosen.iter().any(|id| case["id"] == id.as_str()))
            .filter_map(|case| case["index"].as_u64().map(|index| index as usize))
            .collect()
    });
    let report = match runtime::test_rules(source, only.as_deref()) {
        Ok(Some(report)) => report,
        Ok(None) => return result,
        Err(error) => {
            result["diagnostics"] = match InvalidRules::of(&error) {
                Some(invalid) if invalid.path == source.path => json!(diagnostics(invalid, Some(&source.text))),
                Some(invalid) => json!(diagnostics(invalid, source.tests.as_ref().map(|(_, text)| text.as_str()))),
                None => json!([at_start(&found.tests, &format!("{error:#}"))]),
            };
            return result;
        }
    };
    let mut results = Vec::new();
    for (case, reported) in listed.iter().zip(report["cases"].as_array().into_iter().flatten()) {
        if reported["skipped"] == true {
            continue;
        }
        let index = case["index"].as_u64().unwrap_or_default() as usize;
        results.push(json!({"id": case["id"], "name": case["name"], "location": case["location"],
            "status": if reported["ok"] == true { "pass" } else { "fail" },
            "failures": failures(found, &positions, index, reported)}));
    }
    result["cases"] = json!(results);
    let rules = Positions::read(Some(&source.text));
    let ids: Vec<Value> = rules
        .document()
        .and_then(|document| document.value["rules"].as_array().cloned())
        .unwrap_or_default();
    let coverage: Vec<Value> = report["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|rule| rule["problems"].as_array().is_some_and(|problems| !problems.is_empty()))
        .map(|rule| {
            let pointer = ids
                .iter()
                .position(|entry| entry["id"] == rule["rule"])
                .map_or_else(|| "/rules".to_owned(), |index| format!("/rules/{index}/id"));
            json!({"rule": rule["rule"], "problems": rule["problems"], "location": location(&found.rules, rules.at(&pointer))})
        })
        .collect();
    result["coverage"] = json!(coverage);
    result["durationMs"] = json!(started.elapsed().as_millis() as u64);
    result
}

/// `POST /api/rule-tests/run`: runs the selected rule tests files (all by default), each for its projection.
pub fn run(runner: &Runner, request: &RunRequest) -> Result<Value> {
    // Only the projections the request could select are read: its projection, and those whose files its path can be.
    let (mut found, _) = found(runner, |id| {
        request.projection.as_deref().is_none_or(|wanted| wanted == id)
            && request.path.as_deref().is_none_or(|path| runtime::may_hold_rules(id, path))
    })?;
    if let Some(path) = &request.path {
        found.retain(|found| &found.tests == path);
        ensure!(
            !found.is_empty(),
            "{path} is not the rule tests file of a defined projection in the working tree"
        );
    }
    let results: Vec<Value> = found.iter().map(|found| run_found(found, request.cases.as_deref())).collect();
    Ok(json!({"results": results}))
}
