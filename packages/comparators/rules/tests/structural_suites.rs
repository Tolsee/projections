//! Structural rule tests: reading a tests file, judging each case, and
//! whether every rule both fires and has a conforming witness.

use projections_comparator_rules::structural::Rules;
use serde_json::{Value, json};

const RULES: &str = r#"
format: projections.rules
version: 0
rules:
  - id: no-db-calls
    description: d
    enforcement: required
    never: {select: {from: {kind: service}, to: {kind: db}}, reach: direct}
  - id: no-cycles
    description: d
    enforcement: required
    no-cycles: {select: {via: {kind: calls}}}
  - id: one-version
    description: d
    enforcement: required
    same-value: {select: {kind: service}, field: data.version}
  - id: secure-calls
    description: d
    enforcement: required
    must: {select: {from: {kind: service}, via: {kind: calls}}, expression: 'item.data.?secure.orValue(false)', message: item.id}
  - id: tags
    description: d
    enforcement: required
    values: {select: {kind: service}, field: data.tags, none-of: [legacy]}
"#;

const EMPTY: &str = "{protocolVersion: 0, schema: graph/v0, entities: [], relationships: []}";

fn entity(id: &str, kind: &str, data: Value) -> Value {
    json!({"id": id, "kind": kind, "label": id, "data": data})
}

fn extraction(entities: Vec<Value>, relationships: Vec<Value>) -> Value {
    json!({"protocolVersion": 0, "schema": "graph/v0", "entities": entities, "relationships": relationships})
}

fn tests(cases: &str) -> String {
    format!("format: projections.rule-tests\nversion: 0\ncases:\n{cases}")
}

/// One case for one rule, with what it expects of that rule.
fn case(rule: &str, extraction: &Value, expect: &Value) -> String {
    format!("  - name: {rule} case\n    rules: [{rule}]\n    extraction: {extraction}\n    expect: {{{rule}: {expect}}}\n")
}

fn report(cases: &[String]) -> Value {
    Rules::from_yaml(RULES).unwrap().test(&tests(&cases.concat())).unwrap()
}

/// The problems a tests file has, each as its path and message (without the
/// line and column), sorted.
fn problems(text: &str) -> Vec<(String, String)> {
    let failure = match Rules::from_yaml(RULES).unwrap().test(text) {
        Ok(report) => panic!("expected the tests not to load: {report:#}"),
        Err(failure) => failure,
    };
    let mut out: Vec<(String, String)> = failure
        .iter()
        .map(|diagnostic| {
            let message = match diagnostic.message.strip_prefix("Line ") {
                Some(rest) => rest.split_once(": ").expect("a position").1.to_owned(),
                None => diagnostic.message.clone(),
            };
            (diagnostic.path.clone(), message)
        })
        .collect();
    out.sort();
    out
}

fn expect(text: &str, expected: &[(&str, &str)]) {
    let mut expected: Vec<(String, String)> = expected
        .iter()
        .map(|(path, message)| ((*path).to_owned(), (*message).to_owned()))
        .collect();
    expected.sort();
    assert_eq!(problems(text), expected, "{text}");
}

fn rule<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["rule"] == id)
        .unwrap()
}

#[test]
fn a_tests_file_is_a_mapping_of_format_version_and_cases() {
    expect("- cases\n", &[("", "Expected a mapping")]);
    expect(
        "extra: 1\n",
        &[
            ("/extra", "Unknown field `extra`; expected $schema, format, version or cases"),
            ("/format", "Expected format `projections.rule-tests`"),
            ("/version", "Expected version 0"),
            ("/cases", "Expected a list of cases"),
        ],
    );
}

#[test]
fn a_case_is_named_and_names_known_rules() {
    expect(
        &tests(&format!(
            "  - 3\n  - {{name: ' ', rules: [tags, nope, 3], extraction: {EMPTY}, expect: {{tags: {{outcome: pass}}}}, colour: red}}\n  - {{name: n, rules: [tags], completeness: 3, extraction: {EMPTY}, expect: {{tags: {{outcome: pass}}}}}}\n"
        )),
        &[
            ("/cases/0", "Expected a mapping"),
            ("/cases/1/name", "Every case has a name"),
            ("/cases/1/rules/1", "The rules file has no rule `nope`"),
            ("/cases/1/rules/2", "Expected a rule's id"),
            (
                "/cases/1/colour",
                "Unknown field `colour`; expected name, rules, extraction, completeness or expect",
            ),
            ("/cases/2/completeness", "Expected a mapping of `entities` and `relationships`"),
        ],
    );
    // Without a list of rules, a case expects every rule's outcome.
    let give = |id: &str| format!("Give rule `{id}`'s expected outcome");
    let (never, cycles, version, secure) = (give("no-db-calls"), give("no-cycles"), give("one-version"), give("secure-calls"));
    expect(
        &tests(&format!(
            "  - {{name: n, rules: tags, extraction: {EMPTY}, expect: {{tags: {{outcome: pass}}}}}}\n"
        )),
        &[
            ("/cases/0/rules", "Expected a list of rule ids"),
            ("/cases/0/expect", &never),
            ("/cases/0/expect", &cycles),
            ("/cases/0/expect", &version),
            ("/cases/0/expect", &secure),
        ],
    );
}

#[test]
fn a_cases_expectations_name_its_rules_and_their_results() {
    let case = |expect: &str| tests(&format!("  - {{name: n, rules: [tags], extraction: {EMPTY}, expect: {expect}}}\n"));
    let give = "Give rule `tags`'s expected outcome";
    expect(
        &case("3"),
        &[
            ("/cases/0/expect", "Expected a mapping of rule ids to results"),
            ("/cases/0/expect", give),
        ],
    );
    expect(
        &case("{nope: {outcome: pass}, tags: 3}"),
        &[
            ("/cases/0/expect/nope", "The rules file has no rule `nope`"),
            ("/cases/0/expect/tags", "Expected a mapping of outcome, selected and violations"),
            ("/cases/0/expect", give),
        ],
    );
    expect(
        &case("{tags: {outcome: fine, count: 1}}"),
        &[
            ("/cases/0/expect/tags/outcome", "Expected pass, violation, inconclusive or error"),
            (
                "/cases/0/expect/tags/count",
                "Unknown field `count`; expected outcome, selected or violations",
            ),
        ],
    );
    expect(
        &case("{tags: {outcome: violation}}"),
        &[("/cases/0/expect/tags", "List every violation the rule reports, by its keys")],
    );
    expect(
        &case("{tags: {outcome: violation, violations: [3]}}"),
        &[(
            "/cases/0/expect/tags/violations",
            "Expected a list of violations, each a mapping of its keys",
        )],
    );
    expect(
        &case("{tags: {outcome: pass}, no-db-calls: {outcome: pass}}"),
        &[("/cases/0/expect", "Rule `no-db-calls` is not among the case's rules")],
    );
}

#[test]
fn a_case_with_an_invalid_extraction_fails_without_judging_rules() {
    let report = report(&[case("tags", &json!({"protocolVersion": 0}), &json!({"outcome": "pass"}))]);
    assert_eq!(report["cases"][0]["ok"], false);
    let failures = report["cases"][0]["failures"].as_array().unwrap();
    assert!(!failures.is_empty());
    assert!(
        failures
            .iter()
            .all(|failure| failure.as_str().unwrap().starts_with("The extraction is invalid: ")),
        "{failures:#?}"
    );
    assert_eq!(rule(&report, "tags")["witnessed"], false);
}

#[test]
fn a_failing_case_says_what_the_rule_found_instead() {
    let legacy = extraction(vec![entity("s1", "service", json!({"tags": ["legacy"]}))], vec![]);
    let listless = extraction(vec![entity("s1", "service", json!({"tags": "legacy"}))], vec![]);
    let clean = extraction(vec![entity("s1", "service", json!({"tags": []}))], vec![]);
    let pass = json!({"outcome": "pass"});
    let partial = format!(
        "  - name: partial\n    rules: [tags]\n    completeness: {{entities: {{service: partial}}}}\n    extraction: {clean}\n    expect: {{tags: {{outcome: pass}}}}\n"
    );
    let report = report(&[
        case("tags", &legacy, &pass),
        case("tags", &listless, &pass),
        partial,
        case(
            "tags",
            &clean,
            &json!({"outcome": "violation", "violations": [{"entity": "s1", "field": "data.tags", "value": "legacy"}]}),
        ),
        case("tags", &clean, &json!({"outcome": "pass", "selected": 3})),
        case("tags", &clean, &json!({"outcome": "pass", "selected": 1})),
    ]);
    let failures = |index: usize| report["cases"][index]["failures"].clone();
    assert_eq!(
        failures(0),
        json!([
            "tags: expected outcome \"pass\", got violation (1 violations), the first being: `s1` has `legacy` in `data.tags`, one of `legacy` (tags)."
        ])
    );
    assert_eq!(
        failures(1),
        json!(["tags: expected outcome \"pass\", got error (0 violations): `data.tags` of `s1` is not a list"])
    );
    assert_eq!(
        failures(2),
        json!(["tags: expected outcome \"pass\", got inconclusive (0 violations): entity kind `service` is partial"])
    );
    assert_eq!(
        failures(3),
        json!([
            "tags: expected outcome \"violation\", got pass (0 violations)",
            "tags: expected violation {\"entity\":\"s1\",\"field\":\"data.tags\",\"value\":\"legacy\"}, which the rule didn't report"
        ])
    );
    assert_eq!(failures(4), json!(["tags: expected 3 selected, got 1"]));
    assert_eq!(failures(5), json!([]));
    // What each expected rule found, beside the failures, for a host to show as a diff with the expectation.
    assert_eq!(
        report["cases"][0]["found"],
        json!({"tags": {"outcome": "violation", "selected": 1, "violations": [{"entity": "s1", "field": "data.tags", "value": "legacy"}]}})
    );
    assert_eq!(
        report["cases"][4]["found"],
        json!({"tags": {"outcome": "pass", "selected": 1, "violations": []}})
    );
    assert_eq!(report["cases"][5]["ok"], true);
    assert_eq!(rule(&report, "tags")["fires"], true);
    assert_eq!(rule(&report, "tags")["witnessed"], true);
}

fn conforming() -> Value {
    extraction(
        vec![
            entity("s1", "service", json!({"version": "1", "tags": []})),
            entity("s2", "service", json!({"version": "1", "tags": []})),
            entity("d", "db", json!({})),
        ],
        vec![json!({"id": "c", "kind": "calls", "from": "s1", "to": "s2", "data": {"secure": true}})],
    )
}

const IDS: [&str; 5] = ["no-db-calls", "no-cycles", "one-version", "secure-calls", "tags"];

#[test]
fn a_passing_case_that_judges_items_witnesses_every_body() {
    let pass = json!({"outcome": "pass"});
    let report = report(&IDS.map(|id| case(id, &conforming(), &pass)));
    for id in IDS {
        let entry = rule(&report, id);
        assert_eq!(
            (entry["witnessed"].as_bool(), entry["fires"].as_bool()),
            (Some(true), Some(false)),
            "{id}"
        );
        assert_eq!(
            entry["problems"],
            json!(["No case shows the rule reporting a violation, so nothing shows it can fire"]),
            "{id}"
        );
    }
    assert_eq!(report["ok"], false);
}

#[test]
fn a_case_that_judges_too_little_witnesses_nothing() {
    let pass = json!({"outcome": "pass"});
    // One service: no database for `to`, no call, a single version to agree on.
    let lone = extraction(vec![entity("s1", "service", json!({"version": "1", "tags": []}))], vec![]);
    let empty = extraction(vec![], vec![]);
    let mut cases: Vec<String> = IDS.map(|id| case(id, &lone, &pass)).to_vec();
    cases.push(case("tags", &empty, &pass));
    let report = report(&cases);
    let never = "No case is a conforming witness: a passing case whose `from` and `to` each match an entity, with relationships the rule doesn't select";
    let judged =
        "No case is a conforming witness: an item the rule judges and doesn't report (an empty selection passes, but witnesses nothing)";
    for (id, witnessed, problem) in [
        ("no-db-calls", false, Some(never)),
        ("no-cycles", false, Some(never)),
        ("one-version", false, Some(judged)),
        ("secure-calls", false, Some(judged)),
        ("tags", true, None),
    ] {
        let entry = rule(&report, id);
        assert_eq!(entry["witnessed"], witnessed, "{id}");
        assert_eq!(
            entry["problems"].as_array().unwrap().get(1).and_then(Value::as_str),
            problem,
            "{id}"
        );
    }
    // An empty selection judges nothing.
    let report = self::report(&[case("tags", &empty, &pass)]);
    assert_eq!(rule(&report, "tags")["problems"][1], judged);
}

#[test]
fn a_violation_witnesses_nothing_and_a_rule_that_fires_and_is_witnessed_is_ok() {
    let cyclic = extraction(
        vec![
            entity("s1", "service", json!({})),
            entity("s2", "service", json!({})),
            entity("d", "db", json!({})),
        ],
        vec![
            json!({"id": "c1", "kind": "calls", "from": "s1", "to": "s2"}),
            json!({"id": "c2", "kind": "calls", "from": "s2", "to": "s1"}),
            json!({"id": "c3", "kind": "uses", "from": "s1", "to": "d"}),
        ],
    );
    let report = report(&[
        case(
            "no-cycles",
            &cyclic,
            &json!({"outcome": "violation", "violations": [{"members": ["s1", "s2"]}]}),
        ),
        case(
            "no-db-calls",
            &cyclic,
            &json!({"outcome": "violation", "violations": [{"from": "s1", "to": "d"}]}),
        ),
    ]);
    assert!(
        report["cases"].as_array().unwrap().iter().all(|case| case["ok"] == true),
        "{report:#}"
    );
    for id in ["no-cycles", "no-db-calls"] {
        assert_eq!(
            (rule(&report, id)["fires"].as_bool(), rule(&report, id)["witnessed"].as_bool()),
            (Some(true), Some(false)),
            "{id}"
        );
    }
    let single = r#"
format: projections.rules
version: 0
rules:
  - id: tags
    description: d
    enforcement: required
    values: {select: {kind: service}, field: data.tags, none-of: [legacy]}
"#;
    let legacy = extraction(
        vec![
            entity("s1", "service", json!({"tags": ["legacy"]})),
            entity("s2", "service", json!({"tags": []})),
        ],
        vec![],
    );
    let report = Rules::from_yaml(single)
        .unwrap()
        .test(&tests(&case(
            "tags",
            &legacy,
            &json!({"outcome": "violation", "selected": 2, "violations": [{"entity": "s1", "field": "data.tags", "value": "legacy"}]}),
        )))
        .unwrap();
    assert_eq!(report["ok"], true, "{report:#}");
    assert_eq!(rule(&report, "tags")["problems"], json!([]));
}

#[test]
fn a_must_over_entities_is_witnessed_by_an_entity_it_judges_true() {
    let rules = r#"
format: projections.rules
version: 0
rules:
  - id: versioned
    description: d
    enforcement: required
    must: {select: {kind: service}, expression: has(item.data.version), message: item.id}
"#;
    let services = extraction(vec![entity("s1", "service", json!({"version": "1"}))], vec![]);
    let report = Rules::from_yaml(rules)
        .unwrap()
        .test(&tests(&case("versioned", &services, &json!({"outcome": "pass"}))))
        .unwrap();
    assert_eq!(rule(&report, "versioned")["witnessed"], true);
}

/// Many extractors leave out an empty list (`openapi-spec`'s `data.attributes`), so a case that writes `[]` must find
/// the same with the field absent: an unguarded `exists` errors there with "No such key".
#[test]
fn a_case_must_find_the_same_with_its_empty_lists_left_out() {
    let rules = |expression: &str| {
        format!(
            r#"
format: projections.rules
version: 0
rules:
  - id: secured
    description: d
    enforcement: required
    must: {{select: {{kind: operation}}, expression: '{expression}', message: item.id}}
"#
        )
    };
    let operations = extraction(
        vec![
            entity("open", "operation", json!({"attributes": []})),
            entity(
                "closed",
                "operation",
                json!({"attributes": [{"name": "security", "value": "oauth"}]}),
            ),
        ],
        vec![],
    );
    let expected = json!({"outcome": "violation", "violations": [{"entity": "open"}]});
    let report = |expression: &str| {
        Rules::from_yaml(&rules(expression))
            .unwrap()
            .test(&tests(&case("secured", &operations, &expected)))
            .unwrap()
    };

    let unguarded = report("item.data.attributes.exists(a, a.name == \"security\")");
    assert_eq!(unguarded["ok"], false, "{unguarded:#}");
    let failures = unguarded["cases"][0]["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1, "{failures:#?}");
    let failure = failures[0].as_str().unwrap();
    assert!(
        failure.starts_with("secured: with `data.attributes` of `open` left out"),
        "{failure}"
    );
    assert!(failure.contains("the outcome is error"), "{failure}");
    assert!(failure.contains("No such key"), "{failure}");

    for guarded in [
        "has(item.data.attributes) && item.data.attributes.exists(a, a.name == \"security\")",
        "item.data.?attributes.orValue([]).exists(a, a.name == \"security\")",
    ] {
        let report = report(guarded);
        assert_eq!(report["ok"], true, "{guarded}: {report:#}");
    }

    // The same outcome and count, but another item: the failure names the violations that moved.
    let swapped = report("has(entity(\"open\").data.attributes) == (item.id != \"open\")");
    let failure = swapped["cases"][0]["failures"][0].as_str().unwrap();
    assert!(
        failure.ends_with(
            "left out, as extractors that omit empty lists and objects write them, it doesn't report {\"entity\":\"open\"}; it also reports {\"entity\":\"closed\"}; read a field that may be absent with `has()` or an optional (`item.data.?tags.orValue([])`)"
        ),
        "{failure}"
    );
}

/// An empty object is left out as an empty list is.
#[test]
fn a_case_must_find_the_same_with_its_empty_objects_left_out() {
    let rules = r#"
format: projections.rules
version: 0
rules:
  - id: few-limits
    description: d
    enforcement: required
    must: {select: {kind: operation}, expression: 'item.data.limits.size() < 2', message: item.id}
"#;
    let operations = extraction(
        vec![
            entity("open", "operation", json!({"limits": {}})),
            entity("strict", "operation", json!({"limits": {"rate": 1, "size": 2}})),
        ],
        vec![],
    );
    let report = Rules::from_yaml(rules)
        .unwrap()
        .test(&tests(&case(
            "few-limits",
            &operations,
            &json!({"outcome": "violation", "violations": [{"entity": "strict"}]}),
        )))
        .unwrap();
    let failure = report["cases"][0]["failures"][0].as_str().unwrap();
    assert!(
        failure.starts_with("few-limits: with `data.limits` of `open` left out"),
        "{failure}"
    );
}
