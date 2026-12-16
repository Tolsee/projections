//! Writes: saving definition parts, adopting, and comparator tests.

use std::{fs, path::Path};

use serde_json::{Value, json};

use crate::{
    common::{Fixture, post},
    conformance::conforms,
};

#[tokio::test]
async fn saving_parts_previews_then_writes_the_definition_with_trust() {
    let fixture = Fixture::new(true, false, false).await;
    let file = fixture.root.join("repo/.projections/example.json");
    let original = fs::read_to_string(&file).unwrap();
    let preview = post(
        &fixture,
        json!({"projectionId": "example", "parts": {"renderer": "dag"}, "dryRun": true}),
    )
    .await;
    assert_eq!(preview.status, 200);
    let preview = preview.json();
    conforms("definitionSave", &preview);
    assert_eq!(preview["path"], ".projections/example.json");
    assert_eq!(preview["written"], false);
    assert_eq!(preview["before"], original.as_str());
    assert!(preview["after"].as_str().unwrap().contains("\"renderer\": \"dag\""));
    assert_eq!(fs::read_to_string(&file).unwrap(), original);

    // Saving needs the preview's digest, and refuses a stale one.
    assert_eq!(
        post(&fixture, json!({"projectionId": "example", "parts": {"renderer": "dag"}}))
            .await
            .status,
        400
    );
    let stale = post(
        &fixture,
        json!({"projectionId": "example", "parts": {"renderer": "dag"}, "digest": "sha256:00"}),
    )
    .await;
    assert_eq!(stale.status, 409);
    let saved = post(
        &fixture,
        json!({"projectionId": "example", "parts": {"renderer": "dag"}, "digest": preview["digest"]}),
    )
    .await;
    assert_eq!(saved.status, 200);
    conforms("definitionSave", &saved.json());
    assert_eq!(saved.json()["written"], true);
    assert_eq!(fs::read_to_string(&file).unwrap(), preview["after"].as_str().unwrap());
    let definitions = fixture.get("/api/definitions?ref=working-tree").await.json();
    assert_eq!(definitions["definitions"][0]["renderer"], "dag");

    // Only parts, only valid results.
    assert_eq!(
        post(&fixture, json!({"projectionId": "example", "parts": {"id": "x"}, "dryRun": true}))
            .await
            .status,
        400
    );
    assert_eq!(
        post(
            &fixture,
            json!({"projectionId": "example", "parts": {"extractor": null}, "dryRun": true})
        )
        .await
        .status,
        400
    );

    // Without --trust it previews but never writes.
    let untrusted = Fixture::new(false, false, false).await;
    let previewed = post(
        &untrusted,
        json!({"projectionId": "example", "parts": {"renderer": "dag"}, "dryRun": true}),
    )
    .await;
    assert_eq!(previewed.status, 200);
    let refused = post(
        &untrusted,
        json!({"projectionId": "example", "parts": {"renderer": "dag"}, "digest": previewed.json()["digest"]}),
    )
    .await;
    assert_eq!(refused.status, 403);
}

#[tokio::test]
async fn exploring_proposes_a_conforming_candidate_per_workflow() {
    let fixture = Fixture::new(true, false, false).await;
    let workflows = fixture.root.join("repo/.github/workflows");
    fs::create_dir_all(&workflows).unwrap();
    fs::write(workflows.join("ci.yml"), "on: push\njobs: {}\n").unwrap();
    let candidates = fixture.get("/api/explore").await.json();
    conforms("explore", &candidates);
    let workflow = candidates["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["extractor"] == "github-actions-jobs")
        .expect("a candidate for the workflow");
    assert_eq!(workflow["basis"]["file"], ".github/workflows/ci.yml");
}

#[tokio::test]
async fn adopting_previews_then_writes_with_trust() {
    let fixture = Fixture::new(true, false, false).await;
    let repo = fixture.root.join("repo");
    let write = |path: &'static str, body: Value| {
        let fixture = &fixture;
        async move {
            fixture
                .request("POST", path, fixture.auth(), &serde_json::to_vec(&body).unwrap())
                .await
        }
    };
    // The fixture repository's workflow suggests its jobs.
    let workflows = repo.join(".github/workflows");
    fs::create_dir_all(&workflows).unwrap();
    fs::write(workflows.join("ci.yml"), "on: push\njobs: {}\n").unwrap();
    let id = "github-actions-jobs-ci";
    let candidates = fixture.get("/api/explore").await.json();
    conforms("explore", &candidates);
    assert_eq!(candidates["session"], false);
    assert!(
        candidates["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|candidate| candidate["id"] == id)
    );
    let preview = write("/api/adopt", json!({"projections": [id], "dryRun": true})).await;
    assert_eq!(preview.status, 200);
    let preview = preview.json();
    conforms("adopt", &preview);
    // The definitions directory the repository already uses.
    assert_eq!(preview["files"][0]["path"], format!(".projections/{id}/projection.json"));
    assert!(!repo.join(format!(".projections/{id}/projection.json")).exists());
    assert_eq!(write("/api/adopt", json!({"projections": [id]})).await.status, 400);
    let stale = write("/api/adopt", json!({"projections": [id], "digest": "sha256:00"})).await;
    assert_eq!(stale.status, 409);
    let written = write("/api/adopt", json!({"projections": [id], "digest": preview["digest"]})).await;
    assert_eq!(written.status, 200);
    conforms("adopt", &written.json());
    assert!(repo.join(format!(".projections/{id}/projection.json")).is_file());
    let candidates = fixture.get("/api/explore").await.json();
    conforms("explore", &candidates);
    let jobs = candidates["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["id"] == id)
        .unwrap()
        .clone();
    assert_eq!(jobs["adopted"], id);
    // Nothing writes a CI workflow: where the step goes is the person's decision.
    assert_eq!(write("/api/publish", json!({"dryRun": true})).await.status, 404);
    assert!(!repo.join(".github/workflows/projections.yml").exists());
}

#[tokio::test]
async fn onboarding_writes_need_an_explore_session_or_trust() {
    let fixture = Fixture::new(false, false, false).await;
    let body = serde_json::to_vec(&json!({"projections": ["repository-map"], "digest": "sha256:00"})).unwrap();
    let refused = fixture.request("POST", "/api/adopt", fixture.auth(), &body).await;
    assert_eq!(refused.status, 403);
    // Previews are always allowed, of a built-in extractor explore doesn't propose too.
    let body = serde_json::to_vec(&json!({"projections": ["repository-map"], "dryRun": true})).unwrap();
    assert_eq!(fixture.request("POST", "/api/adopt", fixture.auth(), &body).await.status, 200);
}

/// The example priority order comparator beside the fixture's definition, with a
/// test file of two cases, one writing a snapshot.
fn comparator_tests_repository(repo: &Path) {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/comparators/priority-order");
    fs::create_dir_all(repo.join("tools/fixtures")).unwrap();
    fs::copy(
        example.join("priority-order.comparator.yaml"),
        repo.join("tools/order.comparator.yaml"),
    )
    .unwrap();
    for name in ["before.json", "after.json"] {
        fs::copy(example.join("fixtures").join(name), repo.join("tools/fixtures").join(name)).unwrap();
    }
    fs::write(
        repo.join("tools/order.comparator.test.yaml"),
        "format: projections.comparator-tests\nversion: 0\ncases:\n  - name: core leads\n    before: fixtures/before.json\n    after: fixtures/after.json\n    options: {priority: [package:@acme/core]}\n    expect: {order: [package:@acme/core, package:@acme/docs-site]}\n  - name: snapshot\n    before: fixtures/before.json\n    after: fixtures/after.json\n    snapshot: snapshots/order.json\n",
    )
    .unwrap();
    let definition = repo.join(".projections/example.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&definition).unwrap()).unwrap();
    value["comparator"] = json!("tools/order.comparator.yaml");
    fs::write(definition, serde_json::to_vec(&value).unwrap()).unwrap();
}

#[tokio::test]
async fn comparator_tests_are_listed_and_run_sandboxed() {
    let fixture = Fixture::new(false, false, false).await;
    let repo = fixture.root.join("repo");
    comparator_tests_repository(&repo);
    let run = |body: Value| {
        let fixture = &fixture;
        async move {
            fixture
                .request(
                    "POST",
                    "/api/comparator-tests/run",
                    fixture.auth(),
                    &serde_json::to_vec(&body).unwrap(),
                )
                .await
        }
    };

    let listed = fixture.get("/api/comparator-tests").await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(
        listed.json(),
        json!({"files": [{
            "path": "tools/order.comparator.test.yaml", "comparator": "tools/order.comparator.yaml",
            "projections": ["example"], "diagnostics": [],
            "cases": [
                {"id": "core leads", "name": "core leads", "location": {"path": "tools/order.comparator.test.yaml", "line": 4, "column": 11}},
                {"id": "snapshot", "name": "snapshot", "location": {"path": "tools/order.comparator.test.yaml", "line": 9, "column": 11}},
            ],
        }]})
    );

    // Running needs no trust: comparators run sandboxed.
    let response = run(json!({})).await;
    assert_eq!(response.status, 200, "{}", response.text());
    let results = response.json()["results"].clone();
    assert_eq!(results.as_array().unwrap().len(), 1);
    assert_eq!(results[0]["path"], "tools/order.comparator.test.yaml");
    assert_eq!(results[0]["projection"], "example");
    assert_eq!(results[0]["cases"][0]["status"], "pass");
    assert_eq!(results[0]["cases"][1]["status"], "fail");
    assert_eq!(results[0]["cases"][1]["failures"][0]["expectation"], "/cases/1/snapshot");

    let one = run(json!({"path": "tools/order.comparator.test.yaml", "cases": ["core leads"], "projection": "example"})).await;
    assert_eq!(one.status, 200, "{}", one.text());
    let cases = one.json()["results"][0]["cases"].clone();
    assert_eq!(cases.as_array().unwrap().len(), 1);
    assert_eq!(cases[0]["id"], "core leads");
    assert!(one.json()["results"][0].get("coverage").is_none());

    // `coverage` adds the comparator file's rule coverage.
    let covered = run(json!({"path": "tools/order.comparator.test.yaml", "cases": ["core leads"], "coverage": true})).await;
    assert_eq!(covered.status, 200, "{}", covered.text());
    let coverage = covered.json()["results"][0]["coverage"].clone();
    assert_eq!(coverage["comparator"], "tools/order.comparator.yaml");
    assert_eq!(coverage["entries"]["format"], "projections.rules-coverage");
    assert!(coverage["summary"]["branches"]["total"].as_u64().unwrap() > 0, "{coverage}");
    assert!(coverage["uncovered"].is_array());

    // Writing snapshots writes repository files.
    let update = run(json!({"update": true})).await;
    assert_eq!(update.status, 403, "{}", update.text());
    assert!(update.text().contains("--trust"));
    assert!(!repo.join("tools/snapshots/order.json").exists());
    for invalid in [
        json!({"path": "tools/order.comparator.yaml"}),
        json!({"cases": ["core leads"]}),
        json!({"update": "yes"}),
        json!({"coverage": 1}),
        json!({"projection": "example", "extra": 1}),
    ] {
        assert_eq!(run(invalid.clone()).await.status, 400, "{invalid}");
    }

    // A test file that isn't valid is listed with where it is wrong.
    fs::write(
        repo.join("tools/order.comparator.test.yaml"),
        "format: projections.comparator-tests\nversion: 0\ncases:\n  - name: x\n    before: a.json\n    after: b.json\n",
    )
    .unwrap();
    let listed = fixture.get("/api/comparator-tests").await.json();
    assert_eq!(listed["files"][0]["cases"], json!([]));
    assert_eq!(
        listed["files"][0]["diagnostics"],
        json!([{"pointer": "/cases/0",
            "message": "A case asserts nothing: give it `expect`, a `snapshot`, or both",
            "location": {"path": "tools/order.comparator.test.yaml", "line": 4, "column": 11}}])
    );
    fixture.close().await;

    let trusted = Fixture::new(true, false, false).await;
    let repo = trusted.root.join("repo");
    comparator_tests_repository(&repo);
    let response = trusted
        .request("POST", "/api/comparator-tests/run", trusted.auth(), br#"{"update": true}"#)
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
    let result = &response.json()["results"][0];
    assert_eq!(result["written"], json!(["tools/snapshots/order.json"]));
    assert_eq!(result["cases"][1]["status"], "pass");
    assert!(repo.join("tools/snapshots/order.json").is_file());
    trusted.close().await;
}

const RULES: &str = "format: projections.rules
version: 0
rules:
  - id: relabelled
    description: No item keeps the fixture's label.
    enforcement: required
    must:
      select: {kind: item}
      expression: item.label != 'Native fixture'
      message: prose.code(item.id) + ' keeps the fixture label'
  - id: not-a
    description: No item is called a.
    enforcement: advisory
    must:
      select: {kind: item}
      expression: item.id != 'a'
      message: prose.code(item.id) + ' is called a'
";

const RULE_TESTS: &str = "format: projections.rule-tests
version: 0
cases:
  - name: the fixture is reported
    extraction: {protocolVersion: 0, schema: graph/v0, entities: [{id: a, kind: item, label: Native fixture}], relationships: []}
    expect:
      relabelled: {outcome: violation, violations: [{entity: a}]}
      not-a: {outcome: violation, violations: [{entity: a}]}
  - name: another item conforms
    extraction: {protocolVersion: 0, schema: graph/v0, entities: [{id: b, kind: item, label: B}], relationships: []}
    expect:
      relabelled: {outcome: violation, violations: [{entity: b}]}
      not-a: {outcome: pass}
";

fn rules_repository(repo: &Path) {
    fs::write(repo.join(".projections/example.rules.yaml"), RULES).unwrap();
    fs::write(repo.join(".projections/example.rules.test.yaml"), RULE_TESTS).unwrap();
}

#[tokio::test]
async fn rule_tests_are_listed_and_run_without_trust_each_failure_at_its_expectation() {
    let fixture = Fixture::new(false, false, false).await;
    let repo = fixture.root.join("repo");
    rules_repository(&repo);
    let tests = ".projections/example.rules.test.yaml";
    let listed = fixture.get("/api/rule-tests").await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    assert_eq!(
        listed.json(),
        json!({"files": [{
            "path": tests, "rules": ".projections/example.rules.yaml", "projections": ["example"], "diagnostics": [],
            "cases": [
                {"id": "the fixture is reported", "name": "the fixture is reported", "index": 0, "location": {"path": tests, "line": 4, "column": 11}},
                {"id": "another item conforms", "name": "another item conforms", "index": 1, "location": {"path": tests, "line": 9, "column": 11}},
            ],
        }], "rules": [{"projection": "example", "path": ".projections/example.rules.yaml"}]})
    );

    let run = |body: Value| {
        let fixture = &fixture;
        async move {
            let response = fixture
                .request("POST", "/api/rule-tests/run", fixture.auth(), &serde_json::to_vec(&body).unwrap())
                .await;
            assert_eq!(response.status, 200, "{}", response.text());
            response.json()["results"][0].clone()
        }
    };
    let result = run(json!({})).await;
    assert_eq!(result["projection"], "example");
    assert_eq!(result["diagnostics"], json!([]));
    assert_eq!(result["coverage"], json!([]));
    assert_eq!(result["cases"][0]["status"], "pass");
    let failed = &result["cases"][1];
    assert_eq!(failed["status"], "fail");
    // The failure is at the rule's expectation, with what it expected and what the rule found.
    assert_eq!(failed["failures"][0]["rule"], "relabelled");
    assert_eq!(failed["failures"][0]["location"], json!({"path": tests, "line": 12, "column": 29}));
    let parse = |key: &str| serde_json::from_str::<Value>(failed["failures"][0][key].as_str().unwrap()).unwrap();
    assert_eq!(parse("expected"), json!({"outcome": "violation", "violations": [{"entity": "b"}]}));
    assert_eq!(parse("actual"), json!({"outcome": "pass", "violations": []}));

    let one = run(json!({"path": tests, "cases": ["the fixture is reported"]})).await;
    assert_eq!(one["cases"].as_array().unwrap().len(), 1);
    // Rule tests have no snapshots, so nothing to update.
    let refused = fixture
        .request("POST", "/api/rule-tests/run", fixture.auth(), br#"{"update": true}"#)
        .await;
    assert_eq!(refused.status, 400, "{}", refused.text());

    // A rule no case shows firing is reported at its line in the rules file.
    fs::write(
        repo.join(".projections/example.rules.test.yaml"),
        RULE_TESTS
            .replace(
                "relabelled: {outcome: violation, violations: [{entity: a}]}",
                "relabelled: {outcome: pass}",
            )
            .replace(
                "entities: [{id: a, kind: item, label: Native fixture}]",
                "entities: [{id: a, kind: item, label: A}]",
            ),
    )
    .unwrap();
    let result = run(json!({})).await;
    assert_eq!(result["coverage"][0]["rule"], "relabelled");
    assert_eq!(
        result["coverage"][0]["location"],
        json!({"path": ".projections/example.rules.yaml", "line": 4, "column": 9})
    );
    // One case runs alone, and says nothing of coverage, which takes every case.
    let one = run(json!({"path": tests, "cases": ["another item conforms"]})).await;
    assert_eq!(one["coverage"], json!([]));
    assert_eq!(one["cases"].as_array().unwrap().len(), 1);
    assert_eq!(one["cases"][0]["id"], "another item conforms");

    // A rules file that doesn't load is the run's diagnostics, at their place in it.
    fs::write(
        repo.join(".projections/example.rules.yaml"),
        "format: projections.rules\nversion: 0\nrules: nope\n",
    )
    .unwrap();
    let result = run(json!({})).await;
    assert_eq!(result["cases"], json!([]));
    assert_eq!(result["diagnostics"][0]["location"]["path"], ".projections/example.rules.yaml");
    assert_eq!(result["diagnostics"][0]["location"]["line"], 3, "{result:#}");
    fixture.close().await;
}

#[tokio::test]
async fn enforcing_locates_each_finding_and_keeps_required_and_advisory_apart() {
    let untrusted = Fixture::new(false, false, false).await;
    rules_repository(&untrusted.root.join("repo"));
    let response = untrusted.request("POST", "/api/enforce", untrusted.auth(), b"{}").await;
    // Enforcing is a job: it takes as long as the extractions do, past a request's deadline, and can be cancelled.
    assert_eq!(response.status, 202, "{}", response.text());
    let job = untrusted.finished(response.json()["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "completed", "{job:#}");
    // The extractor is repository code, which runs only with trust: nothing to judge, and no problem in the rules.
    let projection = &job["enforcement"]["projections"][0];
    assert_eq!(projection["enforcement"], "fail");
    assert!(projection["error"]["message"].is_string(), "{projection:#}");
    assert_eq!(projection["problems"], json!([]));
    untrusted.close().await;

    let fixture = Fixture::new(true, false, false).await;
    let repo = fixture.root.join("repo");
    rules_repository(&repo);
    let enforce = |body: &'static [u8]| {
        let fixture = &fixture;
        async move {
            let response = fixture.request("POST", "/api/enforce", fixture.auth(), body).await;
            assert_eq!(response.status, 202, "{}", response.text());
            let job = fixture.finished(response.json()["id"].as_str().unwrap()).await;
            assert_eq!(job["status"], "completed", "{job:#}");
            job["enforcement"].clone()
        }
    };
    let report = enforce(br#"{"projection": "example"}"#).await;
    assert_eq!(report["enforcement"], "fail");
    let projection = &report["projections"][0];
    assert_eq!(projection["rules"], ".projections/example.rules.yaml");
    assert_eq!(projection["verification"]["format"], "projections.verification");
    let rules = ".projections/example.rules.yaml";
    assert_eq!(
        projection["problems"],
        json!([
            {"rule": "example/relabelled", "level": "error", "message": "`a` keeps the fixture label", "location": {"path": rules, "line": 4}},
            {"rule": "example/not-a", "level": "warning", "message": "`a` is called a", "location": {"path": rules, "line": 11}},
        ])
    );

    // An excepted violation is accepted: no problem, and only the advisory rule warns.
    let excepted = RULES.replace(
        "      message: prose.code(item.id) + ' keeps the fixture label'\n",
        "      message: prose.code(item.id) + ' keeps the fixture label'\n    exceptions:\n      - {entity: a, reason: The fixture keeps its label.}\n",
    );
    fs::write(repo.join(rules), excepted).unwrap();
    let report = enforce(b"{}").await;
    assert_eq!(report["enforcement"], "warn");
    let problems = report["projections"][0]["problems"].as_array().unwrap().clone();
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0]["level"], "warning");

    // Rules that don't load are problems at their place.
    fs::write(repo.join(rules), "format: projections.rules\nversion: 0\nrules: nope\n").unwrap();
    let report = enforce(b"{}").await;
    let projection = &report["projections"][0];
    assert_eq!(projection["enforcement"], "fail");
    assert_eq!(projection["problems"][0]["rule"], "unenforceable-rules");
    assert_eq!(projection["problems"][0]["location"]["path"], rules);
    assert_eq!(projection["problems"][0]["location"]["line"], 3, "{projection:#}");
    fixture.close().await;
}
