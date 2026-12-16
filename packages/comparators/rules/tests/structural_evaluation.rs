//! Structural rules: what each body selects and finds, the messages it
//! writes, what it reads for coverage, and how exceptions match.

use projections_comparator_rules::structural::{Completeness, MAX_VIOLATIONS, Options, Rules};
use serde_json::{Value, json};

fn entity(id: &str, kind: &str, data: Value) -> Value {
    json!({"id": id, "kind": kind, "label": id, "data": data})
}

fn relationship(from: &str, to: &str, kind: &str) -> Value {
    json!({"id": format!("{kind}:{from}->{to}"), "kind": kind, "from": from, "to": to})
}

fn related(id: &str, from: &str, to: &str, kind: &str, data: Value) -> Value {
    json!({"id": id, "kind": kind, "from": from, "to": to, "data": data})
}

fn extraction(entities: Vec<Value>, relationships: Vec<Value>) -> Value {
    json!({"protocolVersion": 0, "schema": "graph/v0", "entities": entities, "relationships": relationships})
}

fn canonical() -> Options {
    Options {
        canonical_inputs: true,
        ..Options::default()
    }
}

fn file(sections: &str) -> String {
    format!("format: projections.rules\nversion: 0\n{sections}")
}

/// A file with one required rule, `r`, whose body and exceptions are `rest`.
fn rule(rest: &str) -> String {
    file(&format!(
        "rules:\n  - id: r\n    description: d\n    enforcement: required\n    {rest}\n"
    ))
}

fn enforce(rules: &str, extraction: &Value, completeness: &Value) -> Value {
    let completeness = if completeness.is_null() {
        Completeness::default()
    } else {
        Completeness::parse(completeness).unwrap()
    };
    Rules::from_yaml(rules)
        .unwrap_or_else(|failure| panic!("{failure:?}"))
        .enforce(extraction, completeness, canonical())
        .unwrap()
}

fn verify(rules: &str, extraction: &Value) -> Value {
    enforce(rules, extraction, &Value::Null)
}

fn result<'a>(verification: &'a Value, rule: &str) -> &'a Value {
    verification["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["rule"] == rule)
        .unwrap_or_else(|| panic!("no result for {rule}"))
}

fn only(verification: &Value) -> &Value {
    result(verification, "r")
}

fn keys(result: &Value) -> Vec<Value> {
    result["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| {
            let mut keys = violation.clone();
            for field in ["message", "evidence", "exception", "rejectedBy", "reason"] {
                keys.as_object_mut().unwrap().remove(field);
            }
            keys
        })
        .collect()
}

fn messages(result: &Value) -> Vec<&str> {
    result["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| violation["message"].as_str().unwrap())
        .collect()
}

/// The error a rule's result reports, without the expression's line and column.
fn error(result: &Value) -> &str {
    assert_eq!(result["outcome"], "error", "{result:#}");
    let error = result["error"].as_str().unwrap();
    match error.strip_prefix("line ") {
        Some(rest) => rest.split_once(": ").unwrap().1,
        None => error,
    }
}

fn routes() -> Value {
    extraction(
        vec![
            entity("/b", "route", json!({"open": true})),
            entity("/a", "route", json!({"open": true})),
            entity("/c", "route", json!({"open": false})),
            entity("home", "page", json!({"open": true})),
        ],
        vec![],
    )
}

#[test]
fn must_over_entities_reports_each_failing_item_sorted_by_id() {
    let rules = rule(
        "must: {select: {kind: route}, expression: '!item.data.open', message: \"'route ' + item.id + ' is open'\"}\n    exceptions:\n      - {entity: /b, reason: Public on purpose.}",
    );
    let found = verify(&rules, &routes());
    let found = only(&found);
    assert_eq!(keys(found), vec![json!({"entity": "/a"}), json!({"entity": "/b"})]);
    assert_eq!(messages(found), vec!["route /a is open", "route /b is open"]);
    assert_eq!(found["violations"][0]["evidence"], json!({"entities": ["/a"], "relationships": []}));
    assert_eq!(found["selected"], 3);
    // An entry names one entity's violation.
    assert_eq!(found["violations"][1]["exception"], "/rules/0/exceptions/0");
    assert!(found["violations"][0].get("exception").is_none());
    assert_eq!((found["excepted"].as_u64(), found["unexcepted"].as_u64()), (Some(1), Some(1)));
}

#[test]
fn a_must_message_and_expression_must_give_text_and_a_bool() {
    let must = |expression: &str, message: &str| {
        let rules = rule(&format!(
            "must: {{select: {{kind: route}}, expression: '{expression}', message: \"{message}\"}}"
        ));
        verify(&rules, &routes())
    };
    assert_eq!(
        error(only(&must("!item.data.open", "' '"))),
        "The rule's message `' '` returned an empty string"
    );
    assert_eq!(
        error(only(&must("!item.data.open", "1"))),
        "The rule's message returned Int, not a string"
    );
    assert_eq!(error(only(&must("item.id", "'m'"))), "`item.id` returned String, not a bool");
    let failed = must("item.data.missing", "'m'");
    let failed = only(&failed);
    assert!(failed["error"].as_str().unwrap().starts_with("line 7, column "), "{failed:#}");
    assert!(error(failed).starts_with("`item.data.missing` failed: "), "{failed:#}");
    assert_eq!(failed["violations"], json!([]));
    assert_eq!(failed["enforcement"], "fail");
}

const CALLS: &str = "must:\n      select: {from: {kind: service}, via: {kind: calls}}\n      expression: item.data.?secure.orValue(false) || from.data.?trusted.orValue(false)\n      message: \"item.id + ' from ' + from.id + ' to ' + to.id\"";

fn services() -> Value {
    extraction(
        vec![
            entity("b", "service", json!({})),
            entity("a", "service", json!({})),
            entity("t", "service", json!({"trusted": true})),
            entity("x", "db", json!({})),
        ],
        vec![
            related("r1", "a", "b", "calls", json!({})),
            related("r2", "a", "b", "calls", json!({})),
            related("r3", "b", "a", "calls", json!({"secure": true})),
            related("r4", "t", "a", "calls", json!({})),
            related("r5", "a", "a", "calls", json!({})),
            related("r6", "x", "a", "calls", json!({})),
            related("r7", "a", "b", "reads", json!({})),
        ],
    )
}

#[test]
fn must_over_relationships_reports_each_failing_pair_once() {
    let rules = rule(&format!("{CALLS}\n    exceptions:\n      - {{from: a, to: b, reason: Migrating.}}"));
    let found = verify(&rules, &services());
    let found = only(&found);
    // r1 to r5 are selected; r6 starts outside `from` and r7 is no call.
    assert_eq!(found["selected"], 5);
    assert_eq!(keys(found), vec![json!({"from": "a", "to": "a"}), json!({"from": "a", "to": "b"})]);
    // A pair's message is its first failing relationship's.
    assert_eq!(messages(found), vec!["r5 from a to a", "r1 from a to b"]);
    assert_eq!(
        found["violations"][0]["evidence"],
        json!({"entities": ["a"], "relationships": ["r5"]})
    );
    assert_eq!(
        found["violations"][1]["evidence"],
        json!({"entities": ["a", "b"], "relationships": ["r1", "r2"]})
    );
    assert_eq!(found["violations"][1]["exception"], "/rules/0/exceptions/0");
    assert_eq!(found["unexcepted"], 1);
    // On partial relationships, a failing call is inconclusive rather than a violation.
    let partial = enforce(&rules, &services(), &json!({"relationships": {"calls": "partial"}}));
    let partial = only(&partial);
    assert_eq!(
        (partial["outcome"].as_str(), partial["inconclusive"].as_u64()),
        (Some("inconclusive"), Some(3))
    );
    assert_eq!(partial["violations"], json!([]));
    assert_eq!(partial["missing"], json!(["relationship kind `calls` is partial"]));
}

#[test]
fn must_over_relationships_reads_any_field_of_its_items_and_their_ends() {
    let rules = rule(
        "must: {select: {from: {kind: service}, to: {kind: service}, via: {kind: calls}}, expression: 'item.data.?secure.orValue(false)', message: 'item.id'}",
    );
    let completeness = json!({
        "entities": {"service": {"fields": {"data.trusted": "partial"}}, "db": "partial"},
        "relationships": {"calls": {"fields": {"data.secure": "partial"}}, "reads": "partial"},
    });
    let found = enforce(&rules, &services(), &completeness);
    assert_eq!(
        only(&found)["missing"],
        json!([
            "`data.trusted` of entity kind `service` is partial",
            "`data.secure` of relationship kind `calls` is partial"
        ])
    );
    // A selector that looks up entities reads every kind.
    let looks_up = rule(
        "must: {select: {from: {kind: service}, to: {kind: service}, via: {kind: calls, where: 'entity(\"registry\") == null'}}, expression: 'item.data.?secure.orValue(false)', message: 'item.id'}",
    );
    let found = enforce(&looks_up, &services(), &json!({"entities": {"team": "partial"}}));
    assert_eq!(only(&found)["missing"], json!(["entity kind `team` is partial"]));
    assert_eq!(only(&found)["outcome"], "inconclusive");
}

#[test]
fn a_named_selector_that_looks_up_entities_reads_every_kind() {
    let rules = file(
        "selectors:\n  entities:\n    owned: {description: Owned., kind: route, where: 'entity(\"owner\") == null'}\n    routes: {description: Routes., kind: route}\nrules:\n  - id: owned\n    description: d\n    enforcement: required\n    must: {select: owned, expression: 'true', message: \"'m'\"}\n  - id: routes\n    description: d\n    enforcement: required\n    must: {select: routes, expression: 'true', message: \"'m'\"}\n",
    );
    let found = enforce(&rules, &routes(), &json!({"entities": {"team": "partial"}}));
    assert_eq!(
        (
            result(&found, "owned")["outcome"].as_str(),
            result(&found, "owned")["missing"].clone()
        ),
        (Some("inconclusive"), json!(["entity kind `team` is partial"]))
    );
    assert_eq!(
        (
            result(&found, "routes")["outcome"].as_str(),
            result(&found, "routes")["coverage"].as_str()
        ),
        (Some("pass"), Some("complete"))
    );
}

#[test]
fn selectors_match_data_by_glob_number_and_boolean() {
    let rules = file(
        r#"selectors:
  entities:
    gold: {description: Gold., data: {tier: 'gold*'}}
    platinum: {description: Platinum., kind: package, data: {tier: 'platinum*', count: 1}}
    one: {description: One., data: {count: 1}}
    flagged: {description: Flagged., data: {flag: true}}
    large: {description: Large., where: 'item.data.?size.orValue(0) > 2'}
    databases: {description: Databases., kind: db, id: 'e*'}
  relationships:
    calls: {description: Calls., kind: calls}
    secure: {description: Secure., in: calls, data: {secure: true}}
    insecure: {description: Insecure., in: calls, not: secure}
    to-db: {description: To a database., where: "to.kind == 'db' && from.kind == 'package'"}
rules:
  - id: databases-call-nothing
    description: d
    enforcement: required
    never: {select: {from: databases}, reach: direct}
"#,
    );
    let extraction = extraction(
        vec![
            entity("e1", "package", json!({"tier": "golden", "count": 1.0, "flag": true, "size": 3})),
            entity("e2", "package", json!({"tier": "silver", "count": 2, "flag": "true", "size": 1})),
            entity("e3", "db", json!({"tier": 5, "count": "1", "flag": false})),
            entity("e4", "package", json!({})),
        ],
        vec![
            related("c1", "e1", "e3", "calls", json!({"secure": true})),
            related("c2", "e1", "e2", "calls", json!({})),
            related("c3", "e2", "e3", "loads", json!({})),
        ],
    );
    let verification = verify(&rules, &extraction);
    let matched = |name: &str| verification["selectors"][name]["matched"].as_u64();
    assert_eq!(matched("gold"), Some(1));
    assert_eq!(matched("platinum"), Some(0));
    assert_eq!(matched("one"), Some(1));
    assert_eq!(matched("flagged"), Some(1));
    assert_eq!(matched("large"), Some(1));
    assert_eq!(matched("databases"), Some(1));
    assert_eq!(matched("calls"), Some(2));
    assert_eq!(matched("secure"), Some(1));
    assert_eq!(matched("insecure"), Some(1));
    assert_eq!(matched("to-db"), Some(2));
    // A `data` glob that matches no candidate is reported; an exact value isn't.
    assert_eq!(
        verification["selectors"]["platinum"]["unmatchedGlobs"],
        json!([{"field": "data.tier", "glob": "platinum*"}])
    );
    assert_eq!(verification["selectors"]["gold"]["unmatchedGlobs"], json!([]));
    assert_eq!(verification["selectors"]["databases"]["unmatchedGlobs"], json!([]));
    assert_eq!(verification["selectors"]["calls"]["collection"], "relationships");
    assert_eq!(result(&verification, "databases-call-nothing")["outcome"], "pass");
    assert_eq!(verification["enforcement"], "pass");
}

#[test]
fn a_selector_field_holding_a_list_or_an_object_is_an_error() {
    let rules = file(
        r#"selectors:
  entities:
    gold: {description: Gold., data: {tier: 'gold*'}}
    named: {description: Named., name: 'a*'}
    pathed: {description: Pathed., path: 'p/*'}
    ided: {description: IDs., id: 'e*'}
  relationships:
    heavy: {description: Heavy., where: 'item.data.weight > 1'}
rules:
  - id: gold-calls-nothing
    description: d
    enforcement: advisory
    never: {select: {from: gold}, reach: direct}
"#,
    );
    let extraction = extraction(
        vec![
            entity("e1", "package", json!({"tier": ["gold"], "name": {"first": "a"}, "path": ["p/x"]})),
            entity("e2", "package", json!({})),
        ],
        vec![related("c1", "e1", "e2", "calls", json!({}))],
    );
    let verification = verify(&rules, &extraction);
    let selectors = &verification["selectors"];
    assert_eq!(
        selectors["gold"]["error"],
        "Selector field `data.tier` holds a list or an object at `e1`; judge it with `values` or `where`"
    );
    assert!(selectors["gold"].get("matched").is_none());
    assert_eq!(
        selectors["named"]["error"],
        "Selector field `name` compares with `data.name`, which holds a list or an object at `e1`; judge it with `values` or `where`"
    );
    assert_eq!(
        selectors["pathed"]["error"],
        "Selector field `path` compares with `data.path`, which holds a list or an object at `e1`; judge it with `values` or `where`"
    );
    // `name` and `path` are read only when the selector constrains them.
    assert_eq!(selectors["ided"]["matched"], 2);
    assert!(
        selectors["heavy"]["error"]
            .as_str()
            .unwrap()
            .contains("`item.data.weight > 1` failed: "),
        "{selectors:#}"
    );
    assert!(selectors["heavy"].get("matched").is_none());
    // A rule whose selector fails is an error, which fails even an advisory rule.
    let found = result(&verification, "gold-calls-nothing");
    assert_eq!(found["outcome"], "error");
    assert_eq!(found["enforcement"], "fail");
    assert_eq!(verification["enforcement"], "fail");
}

#[test]
fn values_reports_each_value_outside_or_among_the_listed_ones() {
    let rules = file(
        "rules:\n  - id: tags-subset\n    description: d\n    enforcement: required\n    values: {select: {kind: package}, field: data.tags, subset-of: [a, b]}\n  - id: ports-none\n    description: d\n    enforcement: advisory\n    values: {select: {kind: package}, field: data.ports, none-of: [1, 22, x]}\n",
    );
    let extraction = extraction(
        vec![
            entity("p1", "package", json!({"tags": ["z", "a", "y"], "ports": [22, 80]})),
            entity("p2", "package", json!({"tags": null})),
            entity("p3", "package", json!({})),
            entity("p4", "package", json!({"tags": ["a", "b"], "ports": ["x"]})),
        ],
        vec![],
    );
    let verification = verify(&rules, &extraction);
    let subset = result(&verification, "tags-subset");
    assert_eq!(
        keys(subset),
        vec![
            json!({"entity": "p1", "field": "data.tags", "value": "y"}),
            json!({"entity": "p1", "field": "data.tags", "value": "z"}),
        ]
    );
    assert_eq!(
        messages(subset),
        vec![
            "`p1` has `y` in `data.tags`, outside `a` and `b` (tags-subset).",
            "`p1` has `z` in `data.tags`, outside `a` and `b` (tags-subset)."
        ]
    );
    // An absent or null list holds no values.
    assert_eq!(subset["selected"], 4);
    let none = result(&verification, "ports-none");
    assert_eq!(
        messages(none),
        vec![
            "`p1` has `22` in `data.ports`, one of `1`, `22` and `x` (ports-none).",
            "`p4` has `x` in `data.ports`, one of `1`, `22` and `x` (ports-none)."
        ]
    );
    assert_eq!(none["enforcement"], "warn");
    let nested = Value::from(vec![entity("p5", "package", json!({"tags": [{"k": 1}]}))]);
    let verification = verify(&rules, &extraction_of(nested));
    assert_eq!(
        error(result(&verification, "tags-subset")),
        "`data.tags` of `p5` holds {\"k\":1}, not a string, number or Boolean"
    );
}

fn extraction_of(entities: Value) -> Value {
    json!({"protocolVersion": 0, "schema": "graph/v0", "entities": entities, "relationships": []})
}

#[test]
fn same_value_reads_id_kind_or_data_and_passes_when_all_agree() {
    let rules = rule("same-value: {select: {id: 'p*'}, field: kind}");
    let mixed = extraction(
        vec![
            entity("p1", "package", json!({})),
            entity("p2", "library", json!({})),
            entity("q", "tool", json!({})),
        ],
        vec![],
    );
    let found = verify(&rules, &mixed);
    assert_eq!(keys(only(&found)), vec![json!({"field": "kind", "value": ["library", "package"]})]);
    assert_eq!(
        messages(only(&found)),
        vec!["The selected entities hold 2 values of `kind`: `library` and `package` (r)."]
    );
    assert_eq!(only(&found)["violations"][0]["evidence"]["entities"], json!(["p1", "p2"]));
    let agreeing = extraction(vec![entity("p1", "package", json!({})), entity("p2", "package", json!({}))], vec![]);
    let found = verify(&rules, &agreeing);
    assert_eq!(
        (only(&found)["outcome"].as_str(), only(&found)["selected"].as_u64()),
        (Some("pass"), Some(2))
    );
}

#[test]
fn a_rules_own_message_replaces_the_generated_one() {
    let pair = extraction(
        vec![
            entity("a", "package", json!({"tags": ["x"], "v": "1"})),
            entity("b", "package", json!({"v": "2"})),
        ],
        vec![relationship("a", "b", "uses"), relationship("b", "a", "uses")],
    );
    let found = verify(
        &rule("never: {select: {from: {id: a}}, reach: direct, message: \"'from ' + violation.from + ' to ' + to.id\"}"),
        &pair,
    );
    assert_eq!(messages(only(&found)), vec!["from a to b"]);
    let found = verify(
        &rule("values: {select: {id: a}, field: data.tags, none-of: [x], message: \"item.id + ' has ' + violation.value\"}"),
        &pair,
    );
    assert_eq!(messages(only(&found)), vec!["a has x"]);
    let found = verify(
        &rule(
            "same-value: {select: {kind: package}, field: data.v, message: \"string(size(violation.value)) + ' versions' + (item == null ? '' : '!')\"}",
        ),
        &pair,
    );
    assert_eq!(messages(only(&found)), vec!["2 versions"]);
    let found = verify(
        &rule("no-cycles: {select: {}, message: \"string(size(violation.members)) + ' in a cycle'\"}"),
        &pair,
    );
    assert_eq!(messages(only(&found)), vec!["2 in a cycle"]);
    let found = verify(&rule("never: {select: {from: {id: a}}, reach: direct, message: '1'}"), &pair);
    assert_eq!(error(only(&found)), "The rule's message returned Int, not a string");
}

#[test]
fn generated_messages_escape_ids_and_name_values_as_code() {
    let extraction = extraction(
        vec![entity("a`b", "package", json!({})), entity("c\\d", "package", json!({}))],
        vec![relationship("a`b", "c\\d", "uses")],
    );
    let found = verify(&rule("never: {select: {from: {kind: package}}, reach: direct}"), &extraction);
    assert_eq!(messages(only(&found)), vec!["`a\\`b` uses `c\\\\d` directly (r). d."]);
}

#[test]
fn no_cycles_ignores_an_entity_outside_every_cycle() {
    let extraction = extraction(
        vec![
            entity("a", "package", json!({})),
            entity("b", "package", json!({})),
            entity("c", "package", json!({})),
        ],
        vec![
            relationship("a", "b", "uses"),
            relationship("b", "a", "uses"),
            relationship("c", "a", "uses"),
        ],
    );
    let found = verify(&rule("no-cycles: {select: {}}"), &extraction);
    assert_eq!(keys(only(&found)), vec![json!({"members": ["a", "b"]})]);
    assert_eq!(messages(only(&found)), vec!["`a` and `b` form a cycle (r)."]);
    assert_eq!(only(&found)["selected"], 3);
}

const LAYERS: &str = "tables:\n  layers:\n    description: L.\n    key: data.path\n    columns: [production]\n    rows:\n      - {key: app, production: [lib]}\n      - {key: lib}\n      - {key: tool, production: [lib]}\n";

fn layered() -> Value {
    extraction(
        vec![
            entity("app", "package", json!({"path": "app"})),
            entity("lib", "package", json!({"path": "lib"})),
            entity("stray", "package", json!({"path": "stray"})),
            entity("nopath", "package", json!({})),
            entity("tool", "package", json!({"path": "tool"})),
        ],
        vec![
            relationship("app", "lib", "production"),
            relationship("app", "nopath", "production"),
            relationship("stray", "app", "production"),
            relationship("app", "stray", "development"),
            relationship("tool", "app", "production"),
        ],
    )
}

fn only_rule(missing: &str, exceptions: &str) -> String {
    file(&format!(
        "{LAYERS}rules:\n  - id: layered\n    description: d\n    enforcement: required\n    only:\n      scope: {{}}\n      allow:\n        - {{via: {{kind: production}}, to: {{table: layers, columns: [production], missing: {missing}}}}}\n        - {{via: {{kind: development}}}}\n{exceptions}"
    ))
}

#[test]
fn only_skips_sources_without_a_row_when_told_to() {
    let verification = verify(&only_rule("skip", ""), &layered());
    let found = result(&verification, "layered");
    // `stray` has no row, so its dependency isn't judged; `nopath` has no key, so no row lists it.
    assert_eq!(
        keys(found),
        vec![json!({"from": "app", "to": "nopath"}), json!({"from": "tool", "to": "app"})]
    );
    assert_eq!(
        messages(found)[0],
        "`app` is related to `nopath` by `production`, a form no `allow` entry of layered permits. d."
    );
    assert_eq!(found["selected"], 4);
}

#[test]
fn only_reports_a_source_without_a_row_and_an_entry_with_just_from_excepts_that() {
    let exceptions =
        "    exceptions:\n      - {from: nopath, reason: Not laid out yet.}\n      - {from: tool, reason: Names no missing row.}\n";
    let verification = verify(&only_rule("violation", exceptions), &layered());
    let found = result(&verification, "layered");
    assert_eq!(
        keys(found),
        vec![
            json!({"from": "nopath"}),
            json!({"from": "stray"}),
            json!({"from": "app", "to": "nopath"}),
            json!({"from": "tool", "to": "app"}),
        ]
    );
    assert_eq!(
        messages(found)[..2],
        [
            "`nopath` (no `data.path`) has no `layers` row (layered).",
            "`stray` (`data.path` `stray`) has no `layers` row (layered)."
        ]
    );
    assert_eq!(found["violations"][0]["exception"], "/rules/0/exceptions/0");
    // An entry with just `from` never matches a relationship's violation.
    assert!(found["violations"][3].get("exception").is_none());
    assert_eq!(found["staleExceptions"], json!(["/rules/0/exceptions/1"]));
    assert_eq!(found["excepted"], 1);
}

#[test]
fn coverage_follows_what_selectors_read() {
    let missing = |rules: &str, completeness: Value| {
        let found = enforce(rules, &services(), &completeness);
        only(&found).get("missing").cloned().unwrap_or(Value::Null)
    };
    let tier = rule("never: {select: {from: {kind: package, data: {tier: gold}}}, reach: direct}");
    assert_eq!(
        missing(
            &tier,
            json!({"entities": {"package": {"fields": {"data.tier": "partial", "data.other": "partial"}}}})
        ),
        json!(["`data.tier` of entity kind `package` is partial"])
    );
    let selectors = "selectors:\n  relationships:\n    calls: {description: C., kind: calls}\n    secure: {description: S., kind: calls, data: {secure: true}}\n    internal: {description: I., data: {internal: true}}\n    resolved: {description: R., where: \"to.kind != 'missing'\"}\n";
    let never = |via: &str| {
        file(&format!(
            "{selectors}rules:\n  - id: r\n    description: d\n    enforcement: required\n    never: {{select: {{from: {{kind: service}}, to: {{kind: service}}, via: {via}}}, reach: direct}}\n"
        ))
    };
    // A selector `in` another reads that one's kinds.
    assert_eq!(
        missing(
            &never("{in: calls}"),
            json!({"relationships": {"calls": "partial", "loads": "partial"}})
        ),
        json!(["relationship kind `calls` is partial"])
    );
    // Without a kind, every kind; and the `data` fields it matches.
    assert_eq!(
        missing(
            &never("{data: {secure: true}}"),
            json!({"relationships": {"calls": {"fields": {"data.secure": "partial", "data.other": "partial"}}, "loads": "partial"}})
        ),
        json!([
            "`data.secure` of relationship kind `calls` is partial",
            "relationship kind `loads` is partial"
        ])
    );
    let secure = json!({"relationships": {"calls": {"fields": {"data.secure": "partial"}}, "loads": "partial"}});
    assert_eq!(
        missing(&never("{kind: calls, in: secure}"), secure),
        json!(["`data.secure` of relationship kind `calls` is partial"])
    );
    let internal = json!({"relationships": {"calls": {"fields": {"data.internal": "partial"}}}});
    let expected = json!(["`data.internal` of relationship kind `calls` is partial"]);
    assert_eq!(missing(&never("{kind: calls, not: internal}"), internal.clone()), expected);
    assert_eq!(
        missing(&never("{kind: calls, not: {data: {internal: true}}}"), internal.clone()),
        expected
    );
    assert_eq!(missing(&never("{kind: calls}"), internal), Value::Null);
    // An expression reached through `in` or `not` that reads a relationship's ends reads every entity.
    let team = json!({"entities": {"team": "partial"}});
    let every = json!(["entity kind `team` is partial"]);
    assert_eq!(missing(&never("{kind: calls}"), team.clone()), Value::Null);
    assert_eq!(missing(&never("{kind: calls, in: resolved}"), team.clone()), every);
    assert_eq!(missing(&never("{kind: calls, not: resolved}"), team.clone()), every);
    assert_eq!(
        missing(&never("{kind: calls, not: {where: \"to.kind == 'db'\"}}"), team.clone()),
        every
    );
    let allowed = |to: &str| {
        rule(&format!(
            "only: {{scope: {{from: {{kind: service}}, to: {{kind: service}}, via: {{kind: calls}}}}, allow: [{{to: {to}}}, {{via: {{kind: reads}}}}]}}"
        ))
    };
    assert_eq!(missing(&allowed("{kind: service}"), team.clone()), Value::Null);
    assert_eq!(missing(&allowed("{kind: service, where: 'entity(\"x\") == null'}"), team), every);
}

#[test]
fn completeness_declarations_are_checked() {
    let parse = |value: Value| Completeness::parse(&value).err();
    assert_eq!(parse(json!(3)), Some("Expected a mapping of `entities` and `relationships`".into()));
    assert_eq!(
        parse(json!({"things": {}})),
        Some("Unknown field `things`; expected entities or relationships".into())
    );
    assert_eq!(parse(json!({"entities": 3})), Some("`entities` is a mapping of kinds".into()));
    assert_eq!(
        parse(json!({"relationships": {"calls": 3}})),
        Some("`calls`: expected a status or {status, fields}".into())
    );
    assert_eq!(
        parse(json!({"entities": {"route": "maybe"}})),
        Some("`route`: expected complete, partial or unknown".into())
    );
    assert_eq!(
        parse(json!({"entities": {"route": {"fields": {"name": "partial"}}}})),
        Some("`route`: completeness is declared for `data.<field>`, not `name`".into())
    );
    let rules = rule("must: {select: {kind: route}, expression: 'true', message: \"'m'\"}");
    for (declared, gap) in [
        (
            json!({"entities": {"route": {"status": "partial"}}}),
            Some("entity kind `route` is partial"),
        ),
        (json!({"entities": {"route": "unknown"}}), Some("entity kind `route` is unknown")),
        (
            json!({"entities": {"route": "complete"}, "relationships": {"calls": "partial"}}),
            None,
        ),
    ] {
        let found = enforce(&rules, &routes(), &declared);
        assert_eq!(only(&found).get("missing").cloned(), gap.map(|gap| json!([gap])), "{declared}");
        assert_eq!(found["completenessDeclared"], true);
    }
}

#[test]
fn a_rule_reporting_more_than_the_most_violations_is_an_error() {
    let hub = |count: usize| {
        let mut entities = vec![entity("hub", "package", json!({}))];
        let mut relationships = Vec::new();
        for index in 0..count {
            let id = format!("t{index}");
            entities.push(entity(&id, "package", json!({})));
            relationships.push(relationship("hub", &id, "uses"));
        }
        extraction(entities, relationships)
    };
    let rules = rule("never: {select: {from: {id: hub}}, reach: direct}");
    let at_most = verify(&rules, &hub(MAX_VIOLATIONS));
    assert_eq!(only(&at_most)["outcome"], "violation");
    assert_eq!(only(&at_most)["violations"].as_array().unwrap().len(), MAX_VIOLATIONS);
    let over = verify(&rules, &hub(MAX_VIOLATIONS + 1));
    assert_eq!(
        error(only(&over)),
        "The rule found more than 10000 violations; a rule that fires that often is almost certainly selecting the wrong items"
    );
    assert_eq!(only(&over)["violations"], json!([]));
    // Transitively, 101 sources each reach 100 targets.
    let mut entities = vec![entity("hub", "middle", json!({}))];
    let mut relationships = Vec::new();
    for index in 0..101 {
        let source = format!("s{index}");
        entities.push(entity(&source, "source", json!({})));
        relationships.push(relationship(&source, "hub", "uses"));
    }
    for index in 0..100 {
        let target = format!("t{index}");
        entities.push(entity(&target, "target", json!({})));
        relationships.push(relationship("hub", &target, "uses"));
    }
    let transitive = rule("never: {select: {from: {kind: source}, to: {kind: target}}, reach: transitive}");
    let over = verify(&transitive, &extraction(entities, relationships));
    assert!(error(only(&over)).starts_with("The rule found more than 10000 violations"));
}

#[test]
fn entries_match_values_same_value_and_no_cycles_violations() {
    let extraction = extraction(
        vec![
            entity("a", "package", json!({"tags": ["x", "y"], "version": "2.0"})),
            entity("b", "package", json!({"tags": ["x", "y", "z"], "version": "1.0"})),
        ],
        vec![relationship("a", "b", "uses"), relationship("b", "a", "uses")],
    );
    let rules = file(
        "rules:\n  - id: tags\n    description: d\n    enforcement: required\n    values: {select: {kind: package}, field: data.tags, none-of: [x, y, z]}\n    exceptions:\n      - {entity: a, field: data.tags, max: 2, reason: Two at most.}\n      - {entity: b, field: data.tags, max: 2, reason: Over budget.}\n  - id: loose\n    description: d\n    enforcement: required\n    values: {select: {id: a}, field: data.tags, none-of: [x, y, z]}\n    exceptions:\n      - {entity: a, field: data.tags, max: 3, reason: Room to spare.}\n  - id: versions\n    description: d\n    enforcement: required\n    same-value: {select: {kind: package}, field: data.version}\n    exceptions:\n      - {field: data.version, value: ['2.0', '1.0'], reason: Mid-upgrade.}\n  - id: cycles\n    description: d\n    enforcement: required\n    no-cycles: {select: {}}\n    exceptions:\n      - {members: [b, a], reason: Known.}\n",
    );
    let verification = verify(&rules, &extraction);
    let tags = result(&verification, "tags");
    assert_eq!((tags["excepted"].as_u64(), tags["unexcepted"].as_u64()), (Some(2), Some(3)));
    assert_eq!(tags["violations"][0]["exception"], "/rules/0/exceptions/0");
    assert_eq!(
        tags["violations"][2]["rejectedBy"],
        json!({"exception": "/rules/0/exceptions/1", "why": "3 violations on `b`, more than the budget of 2"})
    );
    assert_eq!(tags["looseExceptions"], json!([]));
    assert_eq!(result(&verification, "loose")["looseExceptions"], json!(["/rules/1/exceptions/0"]));
    let versions = result(&verification, "versions");
    assert_eq!(versions["violations"][0]["exception"], "/rules/2/exceptions/0");
    assert_eq!(
        (versions["enforcement"].as_str(), versions["unexcepted"].as_u64()),
        (Some("pass"), Some(0))
    );
    let cycles = result(&verification, "cycles");
    assert_eq!(cycles["violations"][0]["exception"], "/rules/3/exceptions/0");
    assert_eq!(cycles["enforcement"], "pass");
}

#[test]
fn a_renamed_cycle_member_moves_its_entry_but_a_same_value_entry_never_moves() {
    let mut z = entity("z", "package", json!({"version": "1"}));
    z["previousIds"] = json!(["a"]);
    let extraction = extraction(
        vec![z, entity("b", "package", json!({"version": "2"}))],
        vec![relationship("z", "b", "uses"), relationship("b", "z", "uses")],
    );
    let rules = file(
        "rules:\n  - id: cycles\n    description: d\n    enforcement: required\n    no-cycles: {select: {}}\n    exceptions:\n      - {members: [a, b], reason: Known.}\n  - id: versions\n    description: d\n    enforcement: required\n    same-value: {select: {kind: package}, field: data.version}\n    exceptions:\n      - {field: data.version, value: ['1', '3'], reason: Old.}\n",
    );
    let verification = verify(&rules, &extraction);
    let cycles = result(&verification, "cycles");
    assert_eq!(cycles["staleExceptions"], json!(["/rules/0/exceptions/0"]));
    assert_eq!(
        cycles["movedExceptions"],
        json!([{"exception": "/rules/0/exceptions/0", "renames": {"a": "z"}}])
    );
    let versions = result(&verification, "versions");
    assert_eq!(versions["staleExceptions"], json!(["/rules/1/exceptions/0"]));
    assert_eq!(versions["movedExceptions"], json!([]));
}

#[test]
fn an_id_two_entities_claim_as_previous_renames_neither() {
    let mut first = entity("new1", "package", json!({}));
    first["previousIds"] = json!(["old"]);
    let mut second = entity("new2", "package", json!({}));
    second["previousIds"] = json!(["old"]);
    let extraction = extraction(
        vec![first, second, entity("t", "package", json!({}))],
        vec![relationship("new1", "t", "uses"), relationship("new2", "t", "uses")],
    );
    let rules =
        rule("never: {select: {to: {id: t}}, reach: direct}\n    exceptions:\n      - {from: old, to: t, reason: Before the split.}");
    let found = verify(&rules, &extraction);
    assert_eq!(only(&found)["staleExceptions"], json!(["/rules/0/exceptions/0"]));
    assert_eq!(only(&found)["movedExceptions"], json!([]));
}

#[test]
fn an_entry_whose_via_cannot_evaluate_makes_the_rule_an_error() {
    let extraction = extraction(
        vec![entity("a", "package", json!({})), entity("b", "package", json!({}))],
        vec![relationship("a", "b", "uses")],
    );
    let rules = rule(
        "never: {select: {from: {id: a}}, reach: direct}\n    exceptions:\n      - {from: a, to: b, via: {where: 'item.data.weight > 1'}, reason: Light.}",
    );
    let found = verify(&rules, &extraction);
    assert!(error(only(&found)).contains("`item.data.weight > 1` failed: "), "{found:#}");
    assert_eq!(
        (only(&found)["excepted"].as_u64(), only(&found)["violations"].clone()),
        (Some(0), json!([]))
    );
    assert_eq!(only(&found)["staleExceptions"], json!([]));
}

#[test]
fn table_rows_are_visible_to_expressions_as_optional_values() {
    let rules = file(
        "tables:\n  owners: {description: O., key: data.name, columns: [team], rows: [{key: 'web-*', team: [web]}]}\nrules:\n  - id: owned\n    description: d\n    enforcement: required\n    must: {select: {kind: route}, expression: 'tables.owners.row(item).hasValue()', message: \"item.id + ' has no owner'\"}\n  - id: teams\n    description: d\n    enforcement: required\n    must: {select: {kind: route}, expression: 'tables.owners.row(item).orValue({\"team\": []}).team == [\"web\"]', message: \"item.id\"}\n",
    );
    let extraction = extraction(
        vec![
            entity("/a", "route", json!({"name": "web-a"})),
            entity("/b", "route", json!({"name": "api-b"})),
            entity("/c", "route", json!({})),
        ],
        vec![],
    );
    let verification = verify(&rules, &extraction);
    assert_eq!(
        keys(result(&verification, "owned")),
        vec![json!({"entity": "/b"}), json!({"entity": "/c"})]
    );
    assert_eq!(
        keys(result(&verification, "teams")),
        vec![json!({"entity": "/b"}), json!({"entity": "/c"})]
    );
    let misuse = |expression: &str| {
        let rules = file(&format!(
            "tables:\n  owners: {{description: O., key: data.name, columns: [team], rows: [{{key: 'web-*'}}]}}\nrules:\n  - id: r\n    description: d\n    enforcement: required\n    must: {{select: {{kind: route}}, expression: '{expression}', message: \"'m'\"}}\n"
        ));
        let verification = verify(&rules, &extraction);
        error(only(&verification)).to_owned()
    };
    assert!(misuse("tables.owners.row(\"x\").hasValue()").ends_with("row takes an entity"));
    assert!(misuse("tables.owners.row({\"id\": 1}).hasValue()").ends_with("row takes an entity"));
    assert!(misuse("entity(1) == null").ends_with("entity takes an ID"));
}

#[test]
fn a_pair_names_each_end_once_and_says_whether_it_takes_exceptions() {
    let extraction = extraction(
        vec![entity("a", "package", json!({})), entity("b", "package", json!({}))],
        vec![relationship("a", "a", "uses"), relationship("a", "b", "uses")],
    );
    let rules = file(
        "rules:\n  - id: direct\n    description: d\n    enforcement: required\n    never: {select: {from: {id: a}}, reach: direct}\n  - id: transitive\n    description: d\n    enforcement: required\n    never: {select: {from: {id: b}}, reach: transitive}\n  - id: cycles\n    description: d\n    enforcement: required\n    no-cycles: {select: {}}\n",
    );
    let verification = verify(&rules, &extraction);
    let direct = result(&verification, "direct");
    assert_eq!(direct["violations"][0]["evidence"]["entities"], json!(["a"]));
    assert_eq!(direct["violations"][1]["evidence"]["entities"], json!(["a", "b"]));
    let takes = |id: &str| result(&verification, id)["takesExceptions"].clone();
    assert_eq!(
        (takes("direct"), takes("transitive"), takes("cycles")),
        (json!(true), json!(false), json!(true))
    );
}

#[test]
fn a_budget_over_its_from_says_how_many_violations_it_found() {
    let extraction = extraction(
        vec![
            entity("app", "package", json!({})),
            entity("a", "package", json!({})),
            entity("b", "package", json!({})),
        ],
        vec![relationship("app", "a", "uses"), relationship("app", "b", "uses")],
    );
    let rules = rule("never: {select: {from: {id: app}}, reach: direct}\n    exceptions:\n      - {from: app, max: 1, reason: Counted.}");
    let found = verify(&rules, &extraction);
    assert_eq!(
        only(&found)["violations"][0]["rejectedBy"]["why"],
        "2 violations on `app`, more than the budget of 1"
    );
}

#[test]
fn without_exceptions_another_extractor_version_changes_nothing() {
    let rules = file(
        "recorded-with: {extractor: x, version: '1'}\nrules:\n  - id: r\n    description: d\n    enforcement: required\n    never: {select: {}, reach: direct}\n",
    );
    let other = Options {
        extractor: Some(projections_comparator_rules::structural::Recorded {
            extractor: "x".into(),
            version: "2".into(),
        }),
        ..canonical()
    };
    let extraction = extraction(vec![entity("a", "package", json!({}))], vec![]);
    let verification = Rules::from_yaml(&rules)
        .unwrap()
        .enforce(&extraction, Completeness::default(), other)
        .unwrap();
    assert_eq!(verification["exceptions"]["current"], false);
    assert_eq!(verification["enforcement"], "pass");
}

#[test]
fn selectors_match_numbers_by_value_and_exclude_what_not_names() {
    let rules = file(
        "selectors:\n  entities:\n    one: {description: One., data: {count: 1}}\n    named: {description: Named., kind: package, name: 'a*'}\n  relationships:\n    secure: {description: Secure., data: {secure: true}}\n    insecure: {description: Insecure., kind: calls, not: secure}\nrules: []\n",
    );
    let extraction = extraction(
        vec![
            entity("e1", "package", json!({"count": 1.0, "name": "b"})),
            entity("e2", "package", json!({"count": 1, "name": "c"})),
            entity("e3", "package", json!({"count": 2})),
            entity("a1", "library", json!({"name": "a1"})),
        ],
        vec![
            related("c1", "e1", "e2", "calls", json!({"secure": true})),
            related("c2", "e1", "e3", "calls", json!({})),
            related("c3", "e2", "e3", "calls", json!({})),
        ],
    );
    let verification = verify(&rules, &extraction);
    let selectors = &verification["selectors"];
    assert_eq!(selectors["one"]["matched"], 2);
    assert_eq!(selectors["insecure"]["matched"], 2);
    // `a1` matches the name, but isn't a package: the glob matched no candidate.
    assert_eq!(selectors["named"]["matched"], 0);
    assert_eq!(selectors["named"]["unmatchedGlobs"], json!([{"field": "name", "glob": "a*"}]));
}

#[test]
fn transitive_never_counts_the_relationships_it_follows() {
    let extraction = extraction(
        vec![
            entity("a", "package", json!({})),
            entity("b", "package", json!({})),
            entity("c", "package", json!({})),
        ],
        vec![
            relationship("a", "b", "uses"),
            relationship("b", "c", "uses"),
            relationship("c", "a", "loads"),
        ],
    );
    let found = verify(
        &rule("never: {select: {from: {id: a}, to: {id: c}, via: {kind: uses}}, reach: transitive}"),
        &extraction,
    );
    assert_eq!(only(&found)["selected"], 2);
}

#[test]
fn a_where_reads_any_field_of_what_it_selects() {
    let entities = rule(
        "never: {select: {from: {kind: service, where: 'item.data.?tier.orValue(\"\") == \"gold\"'}, to: {kind: service}}, reach: direct}",
    );
    assert_eq!(
        enforce(
            &entities,
            &services(),
            &json!({"entities": {"service": {"fields": {"data.tier": "partial"}}}})
        )["results"][0]["missing"],
        json!(["`data.tier` of entity kind `service` is partial"])
    );
    let relationships = rule(
        "never: {select: {from: {kind: service}, to: {kind: service}, via: {kind: calls, where: 'item.data.?secure.orValue(false)'}}, reach: direct}",
    );
    assert_eq!(
        enforce(
            &relationships,
            &services(),
            &json!({"relationships": {"calls": {"fields": {"data.weight": "partial"}}}})
        )["results"][0]["missing"],
        json!(["`data.weight` of relationship kind `calls` is partial"])
    );
}

#[test]
fn a_values_field_reads_the_data_field_its_path_starts_with() {
    let rules = rule("values: {select: {kind: package}, field: data.meta.tags, none-of: [x]}");
    let extraction = extraction(vec![entity("p", "package", json!({"meta": {"tags": ["y"]}}))], vec![]);
    let partial = |field: &str| {
        let found = enforce(
            &rules,
            &extraction,
            &json!({"entities": {"package": {"fields": {field: "partial"}}}}),
        );
        only(&found).get("missing").cloned().unwrap_or(Value::Null)
    };
    assert_eq!(partial("data.meta"), json!(["`data.meta` of entity kind `package` is partial"]));
    assert_eq!(partial("data.other"), Value::Null);
}
