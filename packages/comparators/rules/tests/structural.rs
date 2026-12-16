//! Structural rules: reading, evaluating, enforcing with exceptions, and rule tests.

use projections_comparator_rules::structural::{Completeness, Options, Recorded, Rules, enforce, test};
use serde_json::{Value, json};

fn entity(id: &str, kind: &str, data: Value) -> Value {
    json!({"id": id, "kind": kind, "label": id, "data": data})
}

fn relationship(from: &str, to: &str, kind: &str) -> Value {
    json!({"id": format!("{kind}:{from}->{to}"), "kind": kind, "from": from, "to": to})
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

fn verify(rules: &str, extraction: &Value, options: Options) -> Value {
    Rules::from_yaml(rules)
        .unwrap_or_else(|failure| panic!("{failure:?}"))
        .enforce(extraction, Completeness::default(), options)
        .unwrap()
}

fn load_errors(rules: &str) -> Vec<String> {
    match Rules::from_yaml(rules) {
        Ok(_) => panic!("expected the rules not to load"),
        Err(failure) => failure.iter().map(|diagnostic| diagnostic.message.clone()).collect(),
    }
}

const WORKSPACES: &str = r#"
format: projections.rules
version: 0
selectors:
  entities:
    workspaces:
      description: Every workspace but the repository root.
      kind: package
      not: {path: '.'}
    skins:
      description: Host UI skins.
      in: workspaces
      name: '@acme/skin-*'
    primitives:
      description: The primitives.
      in: workspaces
      name: '@acme/primitives'
    non-skins:
      description: Every workspace that is not a skin.
      in: workspaces
      not: skins
    libraries:
      description: Component libraries.
      kind: external-package
      name: ['@radix-ui/*', lucide-react]
  relationships:
    production:
      description: Run-time dependencies.
      kind: [dependencies, peerDependencies]
    development:
      description: Development dependencies.
      kind: devDependencies
tables:
  layers:
    description: The layering.
    key: data.path
    precedence: first
    columns: [production, development]
    rows:
      - {key: packages/schemas}
      - {key: packages/engine, production: [packages/schemas]}
      - {key: packages/renderers/sdk, production: [packages/schemas]}
      - {key: 'packages/renderers/*', production: [packages/schemas, packages/renderers/sdk], development: [packages/engine]}
rules:
  - id: workspaces-depend-downward
    description: Workspaces depend strictly downward.
    enforcement: required
    only:
      scope:
        from: workspaces
        to: workspaces
      allow:
        - via: production
          to: {table: layers, columns: [production], missing: violation}
        - via: development
          to: {table: layers, columns: [production, development], missing: violation}
  - id: skins-depend-only-on-primitives
    description: Skins depend only on the primitives.
    enforcement: required
    only:
      scope: {from: skins, to: workspaces, via: production}
      allow:
        - to: primitives
  - id: libraries-only-in-skins
    description: Only skins use component libraries.
    enforcement: advisory
    never:
      select: {from: non-skins, to: libraries, via: production}
      reach: direct
"#;

fn workspace(name: &str, path: &str) -> Value {
    entity(&format!("workspace:{name}"), "package", json!({"name": name, "path": path}))
}

fn workspaces() -> Value {
    extraction(
        vec![
            workspace("root", "."),
            workspace("@acme/schemas", "packages/schemas"),
            workspace("@acme/engine", "packages/engine"),
            workspace("@acme/graph", "packages/renderers/graph"),
            workspace("@acme/example", "packages/example"),
            entity("package:lucide-react", "external-package", json!({"name": "lucide-react"})),
            entity(
                "package:@radix-ui/react-menu",
                "external-package",
                json!({"name": "@radix-ui/react-menu"}),
            ),
        ],
        vec![
            relationship("workspace:root", "workspace:@acme/graph", "devDependencies"),
            relationship("workspace:@acme/engine", "workspace:@acme/schemas", "dependencies"),
            relationship("workspace:@acme/graph", "workspace:@acme/schemas", "dependencies"),
            relationship("workspace:@acme/graph", "workspace:@acme/engine", "devDependencies"),
            relationship("workspace:@acme/graph", "workspace:@acme/engine", "dependencies"),
            relationship("workspace:@acme/graph", "package:lucide-react", "dependencies"),
            relationship("workspace:@acme/engine", "package:@radix-ui/react-menu", "dependencies"),
        ],
    )
}

fn result<'a>(verification: &'a Value, rule: &str) -> &'a Value {
    verification["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["rule"] == rule)
        .unwrap_or_else(|| panic!("no result for {rule}"))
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

#[test]
fn only_judges_the_scope_against_its_allowed_forms_and_table_rows() {
    let verification = verify(WORKSPACES, &workspaces(), canonical());
    let downward = result(&verification, "workspaces-depend-downward");
    assert_eq!(downward["outcome"], "violation");
    assert_eq!(
        keys(downward),
        vec![
            json!({"from": "workspace:@acme/example"}),
            json!({"from": "workspace:@acme/graph", "to": "workspace:@acme/engine"}),
        ]
    );
    let graph = &downward["violations"][1];
    // Only the production dependency is outside the row; the development one is allowed.
    assert_eq!(
        graph["evidence"]["relationships"],
        json!(["dependencies:workspace:@acme/graph->workspace:@acme/engine"])
    );
    assert_eq!(
        downward["violations"][0]["message"],
        "`workspace:@acme/example` (`data.path` `packages/example`) has no `layers` row (workspaces-depend-downward)."
    );
    // The root is outside the scope; four relationships are judged, plus the workspace with no row.
    assert_eq!(downward["selected"], 5);
    assert_eq!(downward["enforcement"], "fail");
    // No skin exists: the rule passes, and its selector reports that it matched nothing.
    let skins = result(&verification, "skins-depend-only-on-primitives");
    assert_eq!((skins["outcome"].as_str(), skins["selected"].as_u64()), (Some("pass"), Some(0)));
    assert_eq!(verification["selectors"]["skins"]["matched"], 0);
    assert_eq!(
        verification["selectors"]["skins"]["unmatchedGlobs"],
        json!([{"field": "name", "glob": "@acme/skin-*"}])
    );
    assert_eq!(verification["selectors"]["workspaces"]["matched"], 4);
    let libraries = result(&verification, "libraries-only-in-skins");
    assert_eq!(libraries["enforcement"], "warn");
    assert_eq!(
        libraries["violations"][0]["message"],
        "`workspace:@acme/engine` depends on `package:@radix-ui/react-menu` directly (libraries-only-in-skins). Only skins use component libraries."
    );
    assert_eq!(verification["enforcement"], "fail");
}

const EXCEPTED: &str = r#"
format: projections.rules
version: 0
selectors:
  entities:
    app: {description: The app., name: app}
rules:
  - id: app-uses-few-libraries
    description: The app uses no libraries.
    enforcement: required
    never:
      select: {from: app}
      reach: direct
    exceptions:
      - from: app
        max: 3
        reason: Counted while the app migrates.
  - id: capabilities
    description: No network.
    enforcement: required
    values:
      select: app
      field: data.capabilities
      none-of: [network, fs]
    exceptions:
      - entity: app
        field: data.capabilities
        value: network
        reason: The app fetches its own updates.
      - entity: app
        field: data.capabilities
        value: process
        reason: No longer true.
"#;

#[test]
fn exceptions_accept_violations_and_fail_when_stale_or_loose() {
    let extraction = extraction(
        vec![
            entity("app", "package", json!({"name": "app", "capabilities": ["network", "fs"]})),
            entity("a", "package", json!({"name": "a"})),
            entity("b", "package", json!({"name": "b"})),
        ],
        vec![relationship("app", "a", "uses"), relationship("app", "b", "uses")],
    );
    let verification = verify(EXCEPTED, &extraction, canonical());
    let budget = result(&verification, "app-uses-few-libraries");
    // Two violations under a budget of three: excepted, but the budget is loose.
    assert_eq!(
        (budget["outcome"].as_str(), budget["excepted"].as_u64()),
        (Some("violation"), Some(2))
    );
    assert_eq!(budget["looseExceptions"], json!(["/rules/0/exceptions/0"]));
    assert_eq!(budget["enforcement"], "fail");
    let values = result(&verification, "capabilities");
    assert_eq!(values["violations"][1]["exception"], "/rules/1/exceptions/0");
    assert_eq!(values["violations"][1]["reason"], "The app fetches its own updates.");
    assert!(values["violations"][0].get("exception").is_none());
    assert_eq!((values["excepted"].as_u64(), values["unexcepted"].as_u64()), (Some(1), Some(1)));
    assert_eq!(values["staleExceptions"], json!(["/rules/1/exceptions/1"]));
    // Off the canonical inputs, nothing is concluded from an absence.
    let local = verify(EXCEPTED, &extraction, Options::default());
    assert_eq!(result(&local, "app-uses-few-libraries")["looseExceptions"], json!([]));
    assert_eq!(result(&local, "app-uses-few-libraries")["enforcement"], "pass");
    assert_eq!(result(&local, "capabilities")["staleExceptions"], json!([]));
}

#[test]
fn a_budget_exceeded_excepts_none_and_via_limits_what_an_entry_accepts() {
    let rules = r#"
format: projections.rules
version: 0
rules:
  - id: budgeted
    description: d
    enforcement: required
    never: {select: {from: {id: app}}, reach: direct}
    exceptions:
      - {from: app, max: 1, reason: Counted.}
  - id: bundles-only
    description: d
    enforcement: required
    never: {select: {from: {id: gallery}, to: {id: cli}}, reach: direct}
    exceptions:
      - from: gallery
        to: cli
        via: {kind: bundles}
        reason: Build time only.
"#;
    let extraction = extraction(
        vec![
            entity("app", "package", json!({})),
            entity("a", "package", json!({})),
            entity("b", "package", json!({})),
            entity("gallery", "package", json!({})),
            entity("cli", "package", json!({})),
        ],
        vec![
            relationship("app", "a", "uses"),
            relationship("app", "b", "uses"),
            relationship("gallery", "cli", "bundles"),
            relationship("gallery", "cli", "loads"),
        ],
    );
    let verification = verify(rules, &extraction, canonical());
    let budgeted = result(&verification, "budgeted");
    assert_eq!((budgeted["excepted"].as_u64(), budgeted["unexcepted"].as_u64()), (Some(0), Some(2)));
    assert_eq!(budgeted["violations"][0]["rejectedBy"]["exception"], "/rules/0/exceptions/0");
    assert_eq!(budgeted["looseExceptions"], json!([]));
    let bundles = result(&verification, "bundles-only");
    assert_eq!(bundles["violations"].as_array().unwrap().len(), 1);
    assert_eq!(
        bundles["violations"][0]["rejectedBy"]["why"],
        "a relationship of the violation is outside the entry's `via`"
    );
    assert_eq!(bundles["staleExceptions"], json!([]));
    assert_eq!(bundles["enforcement"], "fail");
}

#[test]
fn transitive_never_reports_shortest_paths_and_takes_no_exceptions() {
    let rules = r#"
format: projections.rules
version: 0
rules:
  - id: ui-never-reaches-db
    description: The UI never depends on the database layer.
    enforcement: required
    never:
      select: {from: {name: ui}, to: {name: db}, via: {kind: dependencies}}
      reach: transitive
"#;
    let extraction = extraction(
        vec![
            entity("ui", "package", json!({"name": "ui"})),
            entity("api", "package", json!({"name": "api"})),
            entity("store", "package", json!({"name": "store"})),
            entity("db", "package", json!({"name": "db"})),
        ],
        vec![
            relationship("ui", "api", "dependencies"),
            relationship("api", "store", "dependencies"),
            relationship("store", "db", "dependencies"),
            relationship("api", "db", "dependencies"),
            relationship("ui", "db", "devDependencies"),
        ],
    );
    let verification = verify(rules, &extraction, canonical());
    let found = result(&verification, "ui-never-reaches-db");
    assert_eq!(keys(found), vec![json!({"from": "ui", "to": "db"})]);
    assert_eq!(found["violations"][0]["evidence"]["entities"], json!(["ui", "api", "db"]));
    assert_eq!(
        found["violations"][0]["message"],
        "`ui` reaches `db` through `ui` → `api` → `db` (ui-never-reaches-db). The UI never depends on the database layer."
    );
    let errors = load_errors(&format!(
        "{rules}    exceptions:\n      - {{from: ui, to: db, reason: Accepted.}}\n"
    ));
    assert!(errors[0].contains("takes no exceptions"), "{errors:?}");
}

#[test]
fn generated_messages_name_entities_by_label_and_a_never_message_reads_the_path() {
    let named = |id: &str, label: &str| json!({"id": id, "kind": "package", "label": label, "data": {}});
    let workspaces = extraction(
        vec![
            named("workspace:./packages/web", "@acme/web"),
            named("workspace:./packages/ui", "@acme/ui"),
            named("workspace:./packages/db", "@acme/db"),
            // Two entities labelled alike are told apart by their IDs.
            named("workspace:./packages/a/util", "util"),
            named("workspace:./packages/b/util", "util"),
        ],
        vec![
            relationship("workspace:./packages/web", "workspace:./packages/ui", "dependencies"),
            relationship("workspace:./packages/ui", "workspace:./packages/db", "dependencies"),
            relationship("workspace:./packages/a/util", "workspace:./packages/b/util", "dependencies"),
            relationship("workspace:./packages/b/util", "workspace:./packages/a/util", "dependencies"),
        ],
    );
    let rules = |message: &str| {
        format!(
            "format: projections.rules\nversion: 0\nrules:\n  - id: web-never-reaches-db\n    description: D.\n    enforcement: required\n    never:\n      select: {{from: {{id: 'workspace:./packages/web'}}, to: {{id: 'workspace:./packages/db'}}}}\n      reach: transitive\n{message}  - id: no-cycles\n    description: D.\n    enforcement: required\n    no-cycles: {{select: {{}}}}\n"
        )
    };
    let verification = verify(&rules(""), &workspaces, canonical());
    let found = result(&verification, "web-never-reaches-db");
    assert_eq!(
        found["violations"][0]["message"],
        "`@acme/web` reaches `@acme/db` through `@acme/web` → `@acme/ui` → `@acme/db` (web-never-reaches-db). D."
    );
    // Keys stay IDs.
    assert_eq!(
        keys(found),
        vec![json!({"from": "workspace:./packages/web", "to": "workspace:./packages/db"})]
    );
    assert_eq!(
        result(&verification, "no-cycles")["violations"][0]["message"],
        "`workspace:./packages/a/util` and `workspace:./packages/b/util` form a cycle (no-cycles)."
    );
    let reworded = rules(
        "      message: >-\n        prose.code(from.label) + ' ships the database to the browser, through ' + path.map(entity, prose.code(entity.label)).join(' → ') + '.'\n",
    );
    let verification = verify(&reworded, &workspaces, canonical());
    assert_eq!(
        result(&verification, "web-never-reaches-db")["violations"][0]["message"],
        "`@acme/web` ships the database to the browser, through `@acme/web` → `@acme/ui` → `@acme/db`."
    );
    // A label that is another entity's ID would be mistaken for it, so both are called by their IDs.
    let shadowing = extraction(
        vec![named("a", ""), named("b", "a")],
        vec![relationship("a", "b", "dependencies"), relationship("b", "a", "dependencies")],
    );
    assert_eq!(
        result(&verify(&rules(""), &shadowing, canonical()), "no-cycles")["violations"][0]["message"],
        "`a` and `b` form a cycle (no-cycles)."
    );
    // A message that reads the path reads its entities' fields, so a partial field makes a rule that found nothing
    // inconclusive rather than a pass.
    let unreached = "format: projections.rules\nversion: 0\nrules:\n  - id: r\n    description: D.\n    enforcement: required\n    never:\n      select: {from: {kind: package}, to: {kind: database}}\n      reach: transitive\n      message: \"path.map(entity, entity.data.name).join(' → ')\"\n";
    let partial = Completeness::parse(&json!({"entities": {"package": {"fields": {"data.name": "partial"}}}})).unwrap();
    let found = Rules::from_yaml(unreached)
        .unwrap()
        .enforce(&shadowing, partial, canonical())
        .unwrap();
    assert_eq!(result(&found, "r")["outcome"], "inconclusive");
    // Only a `never` rule's message reads `path`.
    let errors = load_errors(&rules("").replace("no-cycles: {select: {}}", "no-cycles: {select: {}, message: 'path.join(\" \")'}"));
    assert!(errors.iter().any(|error| error.contains("path")), "{errors:?}");
}

#[test]
fn no_cycles_reports_components_and_same_value_reports_disagreement() {
    let rules = r#"
format: projections.rules
version: 0
rules:
  - id: no-dependency-cycles
    description: No cycles.
    enforcement: required
    no-cycles:
      select: {via: {kind: depends-on}}
  - id: lockstep
    description: One version.
    enforcement: advisory
    same-value: {select: {kind: package}, field: data.version}
"#;
    let extraction = extraction(
        vec![
            entity("c", "package", json!({"version": "1.0.0"})),
            entity("a", "package", json!({"version": "1.0.0"})),
            entity("b", "package", json!({"version": "1.1.0"})),
            entity("d", "package", json!({"version": "1.0.0"})),
        ],
        vec![
            relationship("a", "b", "depends-on"),
            relationship("b", "c", "depends-on"),
            relationship("c", "a", "depends-on"),
            relationship("d", "d", "depends-on"),
            relationship("d", "a", "depends-on"),
        ],
    );
    let verification = verify(rules, &extraction, canonical());
    assert_eq!(
        keys(result(&verification, "no-dependency-cycles")),
        vec![json!({"members": ["a", "b", "c"]}), json!({"members": ["d"]})]
    );
    assert_eq!(
        keys(result(&verification, "lockstep")),
        vec![json!({"field": "data.version", "value": ["1.0.0", "1.1.0"]})]
    );
    assert_eq!(verification["enforcement"], "fail");
}

#[test]
fn must_runs_cel_and_is_inconclusive_on_partial_data() {
    let rules = r#"
format: projections.rules
version: 0
tables:
  owners:
    description: Owners.
    key: data.name
    columns: [team]
    rows:
      - {key: 'routes-*', team: [web]}
rules:
  - id: routes-are-authenticated
    description: Every route is authenticated.
    enforcement: required
    must:
      select: {kind: route}
      expression: item.data.?authenticated.orValue(false) && tables.owners.row(item).hasValue()
      message: "'route ' + prose.code(item.id) + ' is not authenticated'"
"#;
    let extraction = extraction(
        vec![
            entity("/a", "route", json!({"name": "routes-a", "authenticated": true})),
            entity("/b", "route", json!({"name": "routes-b"})),
        ],
        vec![],
    );
    let verification = verify(rules, &extraction, canonical());
    let found = result(&verification, "routes-are-authenticated");
    assert_eq!(keys(found), vec![json!({"entity": "/b"})]);
    assert_eq!(found["violations"][0]["message"], "route `/b` is not authenticated");
    let completeness = Completeness::parse(&json!({"entities": {"route": {"fields": {"data.authenticated": "partial"}}}})).unwrap();
    let partial = Rules::from_yaml(rules)
        .unwrap()
        .enforce(&extraction, completeness, canonical())
        .unwrap();
    let found = result(&partial, "routes-are-authenticated");
    assert_eq!(
        (found["outcome"].as_str(), found["enforcement"].as_str()),
        (Some("inconclusive"), Some("warn"))
    );
    assert_eq!(found["missing"], json!(["`data.authenticated` of entity kind `route` is partial"]));
    let strict = Options {
        strict: true,
        ..canonical()
    };
    let completeness = Completeness::parse(&json!({"entities": {"route": "partial"}})).unwrap();
    let failed = Rules::from_yaml(rules).unwrap().enforce(&extraction, completeness, strict).unwrap();
    assert_eq!(failed["enforcement"], "fail");
}

#[test]
fn a_rule_that_cannot_evaluate_is_an_error_and_fails() {
    let rules = r#"
format: projections.rules
version: 0
rules:
  - id: names
    description: d
    enforcement: advisory
    values: {select: {kind: package}, field: data.name, none-of: [x]}
"#;
    let verification = verify(
        rules,
        &extraction(vec![entity("a", "package", json!({"name": "a"}))], vec![]),
        canonical(),
    );
    let found = result(&verification, "names");
    assert_eq!(
        (found["outcome"].as_str(), found["enforcement"].as_str()),
        (Some("error"), Some("fail"))
    );
    assert_eq!(found["error"], "`data.name` of `a` is not a list");
    assert_eq!(verification["enforcement"], "fail");
}

#[test]
fn the_file_is_strict_and_says_where() {
    let errors = load_errors(
        r#"
format: projections.rules
version: 0
selectors:
  entities:
    a: {description: A., kind: package, colour: red}
tables:
  t:
    description: T.
    key: data.path
    columns: [c]
    rows:
      - {key: 'packages/*'}
      - {key: packages/sdk}
rules:
  - id: one
    description: d
    enforcement: mandatory
    never: {select: {from: missing}, reach: direct}
  - id: two
    description: d
    enforcement: required
    must: {select: a, expression: item.nope && other}
  - id: three
    description: d
    enforcement: required
    only:
      scope: {from: a}
      allow: [{to: {table: t, columns: [d], missing: skip}}]
    exceptions:
      - {from: x, to: y, reason: ''}
      - {from: x, to: z, reason: Named.}
      - {from: x, max: 2, reason: Counted.}
"#,
    );
    let expected = [
        "Line 6, column 49: Unknown field `colour`",
        "Line 14, column 15: Row `packages/sdk` overlaps the earlier row `packages/*`",
        "Line 18, column 18: Expected the rule's enforcement level",
        "Line 19, column 28: Unknown entity selector `missing`; the file declares `a`",
        "`must` needs a `message`",
        "Unknown variable `other`; this expression can see `item`",
        "Table `t` has no column `d`; it has c",
        "Write the `reason` this violation is acceptable",
        "both cover the same violations",
    ];
    for fragment in expected {
        assert!(
            errors.iter().any(|error| error.contains(fragment)),
            "missing {fragment:?} in {errors:#?}"
        );
    }
}

#[test]
fn a_covered_row_never_applies_even_first_come() {
    let errors = load_errors(
        r#"
format: projections.rules
version: 0
tables:
  t:
    description: T.
    key: data.path
    precedence: first
    columns: [c]
    rows:
      - {key: 'packages/*'}
      - {key: packages/sdk}
rules: []
"#,
    );
    assert!(errors[0].contains("can never apply"), "{errors:?}");
}

const TESTS: &str = r#"
format: projections.rule-tests
version: 0
cases:
  - name: a workspace without a layer row is reported once, even with no dependencies
    rules: [workspaces-depend-downward]
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities:
        - {id: 'workspace:@acme/example', kind: package, label: example, data: {name: '@acme/example', path: packages/example}}
        - {id: 'workspace:@acme/engine', kind: package, label: engine, data: {name: '@acme/engine', path: packages/engine}}
        - {id: 'workspace:@acme/schemas', kind: package, label: schemas, data: {name: '@acme/schemas', path: packages/schemas}}
      relationships:
        - {id: d1, kind: dependencies, from: 'workspace:@acme/engine', to: 'workspace:@acme/schemas'}
    expect:
      workspaces-depend-downward:
        outcome: violation
        violations:
          - from: 'workspace:@acme/example'
  - name: a skin may depend on the primitives, but not on the engine
    rules: [skins-depend-only-on-primitives]
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities:
        - {id: skin, kind: package, label: skin, data: {name: '@acme/skin-a', path: packages/skins/a}}
        - {id: primitives, kind: package, label: primitives, data: {name: '@acme/primitives', path: packages/primitives}}
        - {id: engine, kind: package, label: engine, data: {name: '@acme/engine', path: packages/engine}}
      relationships:
        - {id: d1, kind: dependencies, from: skin, to: primitives}
        - {id: d2, kind: dependencies, from: skin, to: engine}
    expect:
      skins-depend-only-on-primitives:
        outcome: violation
        selected: 2
        violations:
          - {from: skin, to: engine}
"#;

#[test]
fn rule_tests_judge_cases_and_require_a_violation_and_a_witness_per_rule() {
    let rules = Rules::from_yaml(WORKSPACES).unwrap();
    let report = rules.test(TESTS).unwrap();
    assert!(
        report["cases"].as_array().unwrap().iter().all(|case| case["ok"] == true),
        "{report:#}"
    );
    let problems = |rule: &str| {
        report["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["rule"] == rule)
            .unwrap()["problems"]
            .clone()
    };
    assert_eq!(problems("workspaces-depend-downward"), json!([]));
    assert_eq!(problems("skins-depend-only-on-primitives"), json!([]));
    // No case covers the third rule at all.
    assert_eq!(problems("libraries-only-in-skins").as_array().unwrap().len(), 2);
    assert_eq!(report["ok"], false);
    // A wrong expectation fails its case, naming what the rule found instead.
    let wrong = TESTS.replace("- {from: skin, to: engine}", "- {from: skin, to: primitives}");
    let report = rules.test(&wrong).unwrap();
    let failures = report["cases"][1]["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 2, "{failures:#?}");
    assert!(
        failures[1]
            .as_str()
            .unwrap()
            .starts_with("skins-depend-only-on-primitives: unexpected violation")
    );
    // A run of some cases runs only those, in their places, and says nothing of coverage.
    let report = rules.test_cases(&wrong, &[0]).unwrap();
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    assert_eq!(cases[0]["ok"], true);
    assert_eq!(cases[1]["skipped"], true);
    assert_eq!(report["rules"], json!([]));
    assert_eq!(report["ok"], true);
}

#[test]
fn the_module_entry_points_answer_in_json() {
    let input = json!({"protocolVersion": 0, "rules": WORKSPACES, "extraction": workspaces(), "canonicalInputs": true});
    let output: Value = serde_json::from_slice(&enforce(input.to_string().as_bytes())).unwrap();
    assert_eq!(output["verification"]["enforcement"], "fail");
    assert!(output["verification"]["rulesDigest"].as_str().unwrap().starts_with("sha256:"));
    assert_eq!(output["verification"]["completenessDeclared"], false);
    let invalid = json!({"protocolVersion": 0, "rules": "format: nope\n", "extraction": workspaces()});
    let output: Value = serde_json::from_slice(&enforce(invalid.to_string().as_bytes())).unwrap();
    assert!(output["diagnostics"].as_array().is_some_and(|list| !list.is_empty()));
    let input = json!({"protocolVersion": 0, "rules": WORKSPACES, "tests": TESTS});
    let output: Value = serde_json::from_slice(&test(input.to_string().as_bytes())).unwrap();
    assert_eq!(output["report"]["format"], "projections.rule-test-report");
    // A file that doesn't load is named, so a host reports its diagnostics in it.
    let rules_invalid = json!({"protocolVersion": 0, "rules": "format: nope\n", "tests": TESTS});
    let output: Value = serde_json::from_slice(&test(rules_invalid.to_string().as_bytes())).unwrap();
    assert_eq!(output["file"], "rules");
    assert!(output["diagnostics"].as_array().is_some_and(|list| !list.is_empty()));
    let tests_invalid = json!({"protocolVersion": 0, "rules": WORKSPACES, "tests": "format: nope\n"});
    let output: Value = serde_json::from_slice(&test(tests_invalid.to_string().as_bytes())).unwrap();
    assert_eq!(output["file"], "tests");
    assert!(output["diagnostics"].as_array().is_some_and(|list| !list.is_empty()));
}

const RENAMED: &str = r#"
format: projections.rules
version: 0
recorded-with: {extractor: workspace-dependencies, version: '1'}
rules:
  - id: no-libraries
    description: d
    enforcement: required
    never: {select: {to: {id: 'package:*'}}, reach: direct}
    exceptions:
      - {from: 'workspace:@acme/old', to: 'package:left-pad', reason: The old name's reason.}
"#;

fn renamed_extraction() -> Value {
    let mut app = entity("workspace:@acme/new", "package", json!({}));
    app["previousIds"] = json!(["workspace:@acme/old"]);
    extraction(
        vec![app, entity("package:left-pad", "external-package", json!({}))],
        vec![relationship("workspace:@acme/new", "package:left-pad", "dependencies")],
    )
}

#[test]
fn a_declared_rename_moves_an_entry_with_its_reason() {
    let verification = verify(RENAMED, &renamed_extraction(), canonical());
    let found = result(&verification, "no-libraries");
    // The renaming revision fails: the entry is stale and the violation unexcepted, but the entry can move.
    assert_eq!(found["staleExceptions"], json!(["/rules/0/exceptions/0"]));
    assert_eq!(found["unexcepted"], 1);
    assert_eq!(
        found["movedExceptions"],
        json!([{"exception": "/rules/0/exceptions/0", "renames": {"workspace:@acme/old": "workspace:@acme/new"}}])
    );
    assert_eq!(verification["exceptions"]["current"], true);
}

#[test]
fn exceptions_recorded_against_another_identity_version_are_never_stale() {
    let other = Options {
        extractor: Some(Recorded {
            extractor: "workspace-dependencies".into(),
            version: "2".into(),
        }),
        ..canonical()
    };
    let verification = verify(RENAMED, &renamed_extraction(), other);
    let found = result(&verification, "no-libraries");
    // What is observed is still enforced, but nothing is concluded from the entry's absence.
    assert_eq!(
        (found["unexcepted"].as_u64(), found["enforcement"].as_str()),
        (Some(1), Some("fail"))
    );
    assert_eq!(found["staleExceptions"], json!([]));
    assert_eq!(verification["exceptions"]["current"], false);
    assert!(verification["exceptions"]["message"].as_str().unwrap().contains("re-record them"));
    let same = Options {
        extractor: Some(Recorded {
            extractor: "workspace-dependencies".into(),
            version: "1".into(),
        }),
        ..canonical()
    };
    assert_eq!(verify(RENAMED, &renamed_extraction(), same)["exceptions"]["current"], true);
}

#[test]
fn review_fixes_hold() {
    // A selector reads `name` and `path` only when it constrains them.
    let rules = "format: projections.rules\nversion: 0\nrules:\n  - id: ids\n    description: d\n    enforcement: required\n    never: {select: {from: {id: a}}, reach: direct}\n";
    let ids_extraction = extraction(
        vec![
            entity("a", "package", json!({"name": ["listed"]})),
            entity("b", "package", json!({})),
        ],
        vec![relationship("a", "b", "uses")],
    );
    assert_eq!(result(&verify(rules, &ids_extraction, canonical()), "ids")["outcome"], "violation");
    // `$schema` is accepted, as the published schema allows.
    let declared = rules.replace(
        "format:",
        "$schema: https://schemas.projections.githubnext.com/rules/v0.json\nformat:",
    );
    assert!(Rules::from_yaml(&declared).is_ok());
    // A blank message is an error, not a violation without words.
    let blank = rules.replace("reach: direct}", "reach: direct, message: \"' '\"}");
    let found = verify(&blank, &ids_extraction, canonical());
    assert_eq!(result(&found, "ids")["outcome"], "error");
    // Completeness declarations are strict.
    assert!(Completeness::parse(&json!({"entities": {"route": {"statuss": "partial"}}})).is_err());
    assert!(Completeness::parse(&json!({"entities": {"route": {"fields": "partial"}}})).is_err());
    // A rule that looks up entities reads every kind: a partial kind it doesn't select still makes it inconclusive.
    let lookup = "format: projections.rules\nversion: 0\nrules:\n  - id: owned\n    description: d\n    enforcement: required\n    must: {select: {kind: route}, expression: 'entity(\"owner\") != null', message: \"'x'\"}\n";
    let routes = extraction(vec![entity("/r", "route", json!({})), entity("owner", "team", json!({}))], vec![]);
    let partial = Completeness::parse(&json!({"entities": {"team": "partial"}})).unwrap();
    let found = Rules::from_yaml(lookup).unwrap().enforce(&routes, partial, canonical()).unwrap();
    assert_eq!(result(&found, "owned")["outcome"], "inconclusive");
    // Expected violations are a list of mappings.
    let tests = "format: projections.rule-tests\nversion: 0\ncases:\n  - name: n\n    extraction: {protocolVersion: 0, schema: graph/v0, entities: [], relationships: []}\n    expect:\n      ids: {outcome: violation, violations: null}\n";
    assert!(Rules::from_yaml(rules).unwrap().test(tests).is_err());
}

#[test]
fn tokens_estimates_with_the_files_estimator_and_a_rule_message_reads_numbers() {
    let rules = r#"
format: projections.rules
version: 0
tokens: {estimator: 1, family: o200k}
rules:
  - id: small-tools
    description: A tool's description stays small.
    enforcement: required
    must:
      select: {kind: tool}
      expression: tokens(item.data.description) <= 6
      message: "prose.code(item.id) + ' is ' + prose.number(tokens(item.data.description) * 1000) + ' thousandths of a budget'"
"#;
    let tools = extraction(
        vec![
            entity("short", "tool", json!({"description": "Reads a file."})),
            entity(
                "long",
                "tool",
                json!({"description": "Reads every file in the repository, recursively, and summarizes each one."}),
            ),
        ],
        vec![],
    );
    let found = verify(rules, &tools, canonical());
    let violations = &result(&found, "small-tools")["violations"];
    assert_eq!(violations.as_array().map(Vec::len), Some(1), "{found}");
    let long = projections_tokens::estimate(
        "Reads every file in the repository, recursively, and summarizes each one.",
        "1",
        Some("o200k"),
    )
    .unwrap();
    let message = violations[0]["message"].as_str().unwrap();
    // A family named in the call overrides the file's.
    let per_family = rules.replace(
        "tokens(item.data.description) <= 6",
        "tokens(item.data.description, 'claude') == tokens(item.data.description) + 0 || item.id == 'short'",
    );
    let claude = projections_tokens::estimate(
        "Reads every file in the repository, recursively, and summarizes each one.",
        "1",
        Some("claude"),
    )
    .unwrap();
    let judged = verify(&per_family, &tools, canonical());
    let differ = claude.estimate != long.estimate;
    assert_eq!(
        result(&judged, "small-tools")["violations"].as_array().map(Vec::len),
        Some(usize::from(differ)),
        "{judged}"
    );
    let thousands = long.estimate * 1000;
    assert!(message.contains(&format!("{},000", thousands / 1000)), "{message}");
}

#[test]
fn tokens_needs_the_file_to_name_a_version_it_ships() {
    let without = "format: projections.rules\nversion: 0\nrules:\n  - id: t\n    description: d\n    enforcement: required\n    must: {select: {kind: tool}, expression: 'tokens(item.id) < 5', message: \"'x'\"}\n";
    assert!(
        load_errors(without)
            .iter()
            .any(|e| e.contains("`tokens()` needs the rules file to name a token estimator"))
    );
    let newer = without.replace("version: 0\n", "version: 0\ntokens: {estimator: '99'}\n");
    assert!(load_errors(&newer).iter().any(|e| e.contains("newer than this Projections")));
    for spelling in ["1", "1.0", "1e0", "'1'"] {
        let named = without.replace("version: 0\n", &format!("version: 0\ntokens: {{estimator: {spelling}}}\n"));
        assert!(Rules::from_yaml(&named).is_ok(), "estimator: {spelling}");
    }
    for (spelling, error) in [
        ("0", "a whole number"),
        ("1.5", "a whole number"),
        ("-1", "a whole number"),
        ("2.0", "newer than this Projections"),
    ] {
        let named = without.replace("version: 0\n", &format!("version: 0\ntokens: {{estimator: {spelling}}}\n"));
        assert!(load_errors(&named).iter().any(|e| e.contains(error)), "estimator: {spelling}");
    }
    // A call anywhere in an expression needs the estimator.
    for expression in [
        "[tokens(item.id)].size() > 0",
        "{\"n\": tokens(item.id)}.n > 0",
        "[item.id].all(i, tokens(i) > 0)",
    ] {
        let nested = without.replace("tokens(item.id) < 5", expression);
        assert!(load_errors(&nested).iter().any(|e| e.contains("`tokens()` needs")), "{expression}");
    }
    let family = without.replace("version: 0\n", "version: 0\ntokens: {estimator: '1', family: gpt2}\n");
    assert!(load_errors(&family).iter().any(|e| e.contains("unknown token family")));
}
