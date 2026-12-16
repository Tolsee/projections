//! Structural rules' entry points: the JSON calls the rules module exports,
//! and naming a rules file.

use projections_comparator_rules::MAX_INPUT_BYTES;
use projections_comparator_rules::structural::{Rules, enforce, is_rules_file};
use serde_json::{Value, json};

const RULES: &str = r#"
format: projections.rules
version: 0
recorded-with: {extractor: routes, version: 1}
rules:
  - id: routes-are-open
    description: d
    enforcement: required
    must: {select: {kind: route}, expression: 'item.data.open', message: "item.id + ' is closed'"}
    exceptions:
      - {entity: /closed, reason: Private on purpose.}
  - id: no-calls
    description: d
    enforcement: required
    never: {select: {}, reach: direct}
"#;

fn extraction() -> Value {
    json!({
        "protocolVersion": 0,
        "schema": "graph/v0",
        "entities": [
            {"id": "/open", "kind": "route", "label": "/open", "data": {"open": true}},
            {"id": "/closed", "kind": "route", "label": "/closed", "data": {"open": false}},
        ],
        "relationships": [],
    })
}

fn call(input: &Value) -> Value {
    serde_json::from_slice(&enforce(input.to_string().as_bytes())).unwrap()
}

fn request(extra: Value) -> Value {
    let mut input = json!({"protocolVersion": 0, "rules": RULES, "extraction": extraction(), "canonicalInputs": true});
    for (key, value) in extra.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

#[test]
fn a_rules_file_is_named_dot_rules_yaml_or_yml() {
    assert!(is_rules_file("projections/app.rules.yaml"));
    assert!(is_rules_file("app.rules.yml"));
    assert!(!is_rules_file("app.yaml"));
    assert!(!is_rules_file("app.rules.test.yaml"));
    assert!(!is_rules_file("app.rules.test.yml"));
    assert!(is_rules_file("projections/app/rules.yaml"));
    assert!(is_rules_file("rules.yml"));
    assert!(!is_rules_file("app/rules.test.yaml"));
    assert!(!is_rules_file("app/myrules.yaml"));
}

#[test]
fn rules_list_their_ids_in_the_files_order() {
    assert_eq!(Rules::from_yaml(RULES).unwrap().ids(), vec!["routes-are-open", "no-calls"]);
}

#[test]
fn a_request_out_of_bounds_is_an_error() {
    let output: Value = serde_json::from_slice(&enforce(&vec![b' '; MAX_INPUT_BYTES + 1])).unwrap();
    assert_eq!(output, json!({"error": "input-size-limit at /: Input exceeds 64 MiB"}));
    // At the limit exactly, the input is read: these bytes are no JSON.
    let output: Value = serde_json::from_slice(&enforce(&vec![b' '; MAX_INPUT_BYTES])).unwrap();
    assert!(output["error"].as_str().unwrap().starts_with("invalid-json at /: "), "{output}");
    let output = call(&request(json!({"protocolVersion": 1})));
    assert_eq!(
        output,
        json!({"error": "unsupported-version at /protocolVersion: Expected protocolVersion 0"})
    );
    let output = call(&request(json!({"completeness": {"entities": 3}})));
    assert_eq!(
        output,
        json!({"error": "invalid-input at /completeness: `entities` is a mapping of kinds"})
    );
}

#[test]
fn a_request_declares_completeness_and_strictness() {
    let partial = json!({"completeness": {"entities": {"route": "partial"}}});
    let output = call(&request(partial.clone()));
    assert_eq!(output["verification"]["completenessDeclared"], true);
    assert_eq!(output["verification"]["results"][0]["outcome"], "inconclusive");
    assert_eq!(output["verification"]["enforcement"], "warn");
    let mut strict = partial;
    strict["strict"] = json!(true);
    assert_eq!(call(&request(strict))["verification"]["enforcement"], "fail");
    let output = call(&request(json!({"completeness": null})));
    assert_eq!(output["verification"]["completenessDeclared"], false);
    assert_eq!(output["verification"]["enforcement"], "pass");
}

#[test]
fn a_request_names_the_extractor_its_exceptions_are_judged_against() {
    let output = call(&request(json!({"extractor": {"id": "routes", "version": "1"}})));
    let exceptions = &output["verification"]["exceptions"];
    // A numeric `version` in the file is recorded as text.
    assert_eq!(
        exceptions,
        &json!({"current": true, "recordedWith": {"extractor": "routes", "version": "1"}, "extractor": {"extractor": "routes", "version": "1"}})
    );
    assert_eq!(output["verification"]["enforcement"], "pass");
    let output = call(&request(json!({"extractor": {"id": "routes", "version": "2"}})));
    let verification = &output["verification"];
    assert_eq!(verification["exceptions"]["current"], false);
    assert_eq!(
        verification["exceptions"]["message"],
        "The exceptions were recorded against `routes` identity version 1, and this extraction was made by `routes` identity version 2, whose IDs may name items differently. Observed violations are enforced, but no exception is found stale or loose; re-record them with `projections enforce --record`."
    );
    // Every rule passes, but exceptions recorded against other IDs only warn.
    assert_eq!(verification["results"][0]["enforcement"], "pass");
    assert_eq!(verification["enforcement"], "warn");
    // An extractor without a version is no extractor.
    let output = call(&request(json!({"extractor": {"id": "routes"}})));
    assert_eq!(output["verification"]["exceptions"]["extractor"], Value::Null);
    assert_eq!(output["verification"]["exceptions"]["current"], true);
}

const RECORDED: &str = "format: projections.rules
version: 0
rules:
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      - from: a
        to: b
        reason: Gone.
      - from: s
        to: t
        via: {kind: bundles}
        reason: Only when bundled.
";

fn packages() -> Value {
    let package = |id: &str| json!({"id": id, "kind": "package", "label": id});
    let depends = |from: &str, to: &str| json!({"id": format!("{from}->{to}"), "kind": "depends", "from": from, "to": to});
    json!({"protocolVersion": 0, "schema": "graph/v0",
        "entities": [package("q"), package("r"), package("s"), package("t")],
        "relationships": [depends("q", "r"), depends("s", "t")]})
}

fn record_call(input: &Value) -> Value {
    serde_json::from_slice(&projections_comparator_rules::structural::record(input.to_string().as_bytes())).unwrap()
}

#[test]
fn record_returns_the_rewritten_file_what_it_did_and_what_it_left_to_a_person() {
    let input = json!({"protocolVersion": 0, "rules": RECORDED, "extraction": packages(), "canonicalInputs": true, "add": true,
        "extractor": {"id": "workspace-dependencies", "version": "2"}});
    let expected = RECORDED
        .replace(
            "version: 0\n",
            "version: 0\nrecorded-with: {extractor: workspace-dependencies, version: '2'}\n",
        )
        .replace("      - from: a\n        to: b\n        reason: Gone.\n", "")
        + "      - from: q\n        to: r\n        reason: ''\n";
    assert_eq!(
        record_call(&input),
        json!({"recording": {"text": expected, "removed": 1, "moved": 0, "lowered": 0, "added": 1, "undecided": [{
            "rule": "layers",
            "message": "`s` depends on `t` directly (layers). Layers.",
            "exception": "/rules/0/exceptions/1",
            "why": "a relationship of the violation is outside the entry's `via`",
        }]}})
    );
    // Without `add`, and with no extractor named, it only pays down.
    let mut paying = input.clone();
    paying.as_object_mut().unwrap().remove("add");
    paying.as_object_mut().unwrap().remove("extractor");
    let paid = record_call(&paying);
    assert_eq!(paid["recording"]["added"], 0);
    assert_eq!(
        paid["recording"]["text"],
        RECORDED.replace("      - from: a\n        to: b\n        reason: Gone.\n", "")
    );
}

#[test]
fn record_refuses_an_extraction_without_canonical_inputs_and_a_file_that_does_not_load() {
    let mut input = json!({"protocolVersion": 0, "rules": RECORDED, "extraction": packages(), "canonicalInputs": false});
    assert_eq!(
        record_call(&input),
        json!({"error": "invalid-input at /canonicalInputs: Recording needs an extraction made with the definition's own inputs"})
    );
    input["canonicalInputs"] = json!(true);
    input["rules"] = json!("format: projections.rules\nversion: 0\nrules: nope\n");
    let output = record_call(&input);
    assert!(
        output["diagnostics"].as_array().is_some_and(|diagnostics| !diagnostics.is_empty()),
        "{output}"
    );
    input["rules"] = json!(1);
    assert_eq!(
        record_call(&input),
        json!({"error": "invalid-input at /rules: Expected the rules file's text"})
    );
    input["completeness"] = json!("everything");
    input["rules"] = json!(RECORDED);
    assert!(
        record_call(&input)["error"]
            .as_str()
            .is_some_and(|error| error.starts_with("invalid-input at /completeness"))
    );
}
