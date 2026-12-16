//! `projections enforce`: a projection's structural rules, read from the
//! revision it extracts, judge that extraction; `--record` rewrites the rules
//! file; `projections check` runs the rule tests and the rules; `show --all`,
//! the projection step, carries each verification document.

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, process::Output};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

fn cli(root: &Path, args: &[&str]) -> Output {
    cli_with(root, args, &[])
}

/// The CLI's output, its colour left to the test: none unless `vars` force it.
fn cli_with(root: &Path, args: &[&str], vars: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_projections"))
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env_remove("FORCE_COLOR")
        .env_remove("CLICOLOR_FORCE")
        .env_remove("NO_COLOR")
        .envs(vars.iter().copied())
        .output()
        .unwrap()
}

fn extraction(relationships: &[(&str, &str)]) -> Value {
    let entity = |id: &str| json!({"id": id, "kind": "package", "label": id, "data": {"name": id}});
    json!({"protocolVersion": 0, "schema": "graph/v0",
        "entities": [entity("ui"), entity("api"), entity("db")],
        "relationships": relationships.iter().map(|(from, to)| json!({"id": format!("{from}->{to}"), "kind": "depends-on", "from": from, "to": to})).collect::<Vec<_>>()})
}

const RULES: &str = "format: projections.rules
version: 0
selectors:
  entities:
    ui: {description: The UI., name: ui}
rules:
  # The UI goes through the API.
  - id: ui-never-uses-db
    description: The UI never depends on the database directly.
    enforcement: required
    never:
      select: {from: ui, to: {name: db}}
      reach: direct
";

const TESTS: &str = "format: projections.rule-tests
version: 0
cases:
  - name: the UI on the database
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities:
        - {id: u, kind: package, label: u, data: {name: ui}}
        - {id: d, kind: package, label: d, data: {name: db}}
        - {id: a, kind: package, label: a, data: {name: api}}
      relationships:
        - {id: ud, kind: depends-on, from: u, to: d}
    expect:
      ui-never-uses-db: {outcome: violation, violations: [{from: u, to: d}]}
  - name: through the API
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities:
        - {id: u, kind: package, label: u, data: {name: ui}}
        - {id: d, kind: package, label: d, data: {name: db}}
        - {id: a, kind: package, label: a, data: {name: api}}
      relationships:
        - {id: ua, kind: depends-on, from: u, to: a}
    expect:
      ui-never-uses-db: {outcome: pass}
";

fn repository(relationships: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    git(root, &["init", "--template=", "--quiet"]);
    fs::create_dir_all(root.join(".github/projections")).unwrap();
    fs::write(
        root.join(".github/projections/deps.json"),
        json!({"id": "deps", "renderer": "graph", "extractor": {"command": ["node", "extract.mjs"]}}).to_string(),
    )
    .unwrap();
    fs::write(
        root.join("extract.mjs"),
        "import {readFileSync} from 'node:fs'\nprocess.stdout.write(readFileSync('extraction.json'))\n",
    )
    .unwrap();
    fs::write(root.join("extraction.json"), extraction(relationships).to_string()).unwrap();
    fs::write(root.join(".github/projections/deps.rules.yaml"), RULES).unwrap();
    fs::write(root.join(".github/projections/deps.rules.test.yaml"), TESTS).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "Start"]);
    directory
}

fn enforce(root: &Path, extra: &[&str]) -> (Value, Output) {
    let mut args = vec!["enforce", "--trust", "--json"];
    args.extend(extra);
    let output = cli(root, &args);
    let report = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (report, output)
}

#[test]
fn a_required_rule_fails_until_its_violation_is_fixed_or_excepted() {
    let directory = repository(&[("ui", "api"), ("ui", "db")]);
    let root = directory.path();
    let (report, output) = enforce(root, &[]);
    assert_eq!(output.status.code(), Some(1), "{report:#}");
    assert_eq!(report["format"], "projections.enforce");
    let verification = &report["projections"][0];
    assert_eq!(verification["format"], "projections.verification");
    assert_eq!(verification["rules"]["path"], ".github/projections/deps.rules.yaml");
    assert_eq!(verification["extraction"]["canonicalInputs"], true);
    assert_eq!(verification["results"][0]["violations"][0]["from"], "ui");
    let text = String::from_utf8(cli(root, &["enforce", "--trust"]).stdout).unwrap();
    assert!(
        text.contains("✗ `ui` depends on `db` directly (ui-never-uses-db). The UI never depends on the database directly."),
        "{text}"
    );
    assert!(text.ends_with("Structural verification: fail (1 projection)\n"), "{text}");
    // Piped output is plain; FORCE_COLOR colours it, as it would on a terminal, and NO_COLOR doesn't override that.
    assert!(!text.contains('\x1b'), "{text}");
    for vars in [&[("FORCE_COLOR", "1")][..], &[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")]] {
        let coloured = String::from_utf8(cli_with(root, &["enforce", "--trust"], vars).stdout).unwrap();
        assert!(
            coloured.ends_with("Structural verification: \x1b[31mfail\x1b[0m (1 projection)\n"),
            "{vars:?}: {coloured}"
        );
    }
    let refused = String::from_utf8(cli_with(root, &["enforce", "--trust"], &[("NO_COLOR", "1")]).stdout).unwrap();
    assert!(!refused.contains('\x1b'), "{refused}");

    // An exception with a reason accepts it.
    let excepted =
        format!("{RULES}    exceptions:\n      - {{from: ui, to: db, reason: The UI reads reports directly until they move.}}\n");
    fs::write(root.join(".github/projections/deps.rules.yaml"), &excepted).unwrap();
    let (report, output) = enforce(root, &[]);
    assert!(output.status.success(), "{report:#}");
    assert_eq!(report["projections"][0]["results"][0]["outcome"], "violation");
    assert_eq!(report["projections"][0]["results"][0]["enforcement"], "pass");

    // Once the violation is gone, the exception is stale, and recording removes it, keeping the comment above the rule.
    fs::write(root.join("extraction.json"), extraction(&[("ui", "api")]).to_string()).unwrap();
    let (report, output) = enforce(root, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        report["projections"][0]["results"][0]["staleExceptions"],
        json!(["/rules/0/exceptions/0"])
    );
    let (report, output) = enforce(root, &["--record"]);
    assert!(output.status.success(), "{report:#}{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(fs::read_to_string(root.join(".github/projections/deps.rules.yaml")).unwrap(), RULES);
}

#[test]
fn record_add_writes_an_entry_whose_reason_someone_must_write() {
    let directory = repository(&[("ui", "db")]);
    let root = directory.path();
    let (report, output) = enforce(root, &["--record", "--add"]);
    // The file doesn't load until the added entry has a reason.
    assert_eq!(output.status.code(), Some(1), "{report:#}");
    let rules = fs::read_to_string(root.join(".github/projections/deps.rules.yaml")).unwrap();
    assert!(
        rules.ends_with("    exceptions:\n      - from: ui\n        to: db\n        reason: ''\n"),
        "{rules}"
    );
    assert!(report["projections"][0]["error"]["message"].as_str().unwrap().contains("reason"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Write a reason for each added exception"));
}

/// `rules` with one entry on `ui-never-uses-db`, written as `entry`.
fn excepting(rules: &str, entry: &str) -> String {
    format!("{rules}    exceptions:\n      - {entry}\n")
}

/// The rules file's text, which recording rewrites.
fn rules_text(root: &Path) -> String {
    fs::read_to_string(root.join(".github/projections/deps.rules.yaml")).unwrap()
}

#[test]
fn record_moves_an_exception_to_the_ids_a_committed_rename_declares_and_keeps_its_reason() {
    let directory = repository(&[("ui", "db")]);
    let root = directory.path();
    let excepted = excepting(RULES, "{from: ui, to: db, reason: The UI reads reports directly until they move.}");
    fs::write(root.join(".github/projections/deps.rules.yaml"), &excepted).unwrap();
    git(root, &["commit", "--quiet", "-am", "Except"]);
    let (report, output) = enforce(root, &[]);
    assert!(output.status.success(), "{report:#}");

    // The next commit renames `db` to `store`, and the definition's correspondence says so.
    let mut renamed = extraction(&[("ui", "store")]);
    renamed["entities"][2]["id"] = json!("store");
    fs::write(root.join("extraction.json"), renamed.to_string()).unwrap();
    fs::write(
        root.join(".github/projections/deps.json"),
        json!({"id": "deps", "renderer": "graph", "extractor": {"command": ["node", "extract.mjs"]}, "correspondence": {"store": ["db"]}})
            .to_string(),
    )
    .unwrap();
    git(root, &["commit", "--quiet", "-am", "Rename"]);
    let (report, output) = enforce(root, &[]);
    assert_eq!(output.status.code(), Some(1), "{report:#}");
    let result = &report["projections"][0]["results"][0];
    assert_eq!(result["staleExceptions"], json!(["/rules/0/exceptions/0"]));
    assert_eq!(
        result["movedExceptions"],
        json!([{"exception": "/rules/0/exceptions/0", "renames": {"db": "store"}}])
    );

    let (report, output) = enforce(root, &["--record"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{report:#}{stderr}");
    assert!(
        stderr.contains("Recorded .github/projections/deps.rules.yaml: 0 removed, 1 moved, 0 lowered, 0 added.\n"),
        "{stderr}"
    );
    assert_eq!(rules_text(root), excepted.replace("to: db,", "to: store,"));
    let (report, output) = enforce(root, &[]);
    assert!(output.status.success(), "{report:#}");
    let violation = &report["projections"][0]["results"][0]["violations"][0];
    assert_eq!(violation["to"], "store");
    assert_eq!(violation["reason"], "The UI reads reports directly until they move.");
}

#[test]
fn record_brings_exceptions_recorded_with_another_identity_version_up_to_date() {
    // A built-in extractor, which has an identity version: `ui` depends on `db`.
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    git(root, &["init", "--template=", "--quiet"]);
    for (path, manifest) in [
        (
            "package.json",
            json!({"name": "root", "private": true, "workspaces": ["packages/*"]}),
        ),
        (
            "packages/ui/package.json",
            json!({"name": "ui", "version": "1.0.0", "dependencies": {"db": "1.0.0"}}),
        ),
        ("packages/db/package.json", json!({"name": "db", "version": "1.0.0"})),
        (
            ".github/projections/deps.json",
            json!({"id": "deps", "extractor": "workspace-dependencies", "renderer": "dependencies"}),
        ),
    ] {
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), manifest.to_string()).unwrap();
    }
    let recorded_with = |version: &str| {
        let rules = RULES.replacen(
            "version: 0\n",
            &format!("version: 0\nrecorded-with: {{extractor: workspace-dependencies, version: '{version}'}}\n"),
            1,
        );
        excepting(
            &rules,
            "{from: 'workspace:./packages/ui', to: 'workspace:./packages/db', reason: The UI reads reports directly until they move.}",
        )
    };
    fs::write(root.join(".github/projections/deps.rules.yaml"), recorded_with("0")).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "--quiet", "-m", "Recorded with version 0"]);

    // The extractor is at identity version 1: the exception still accepts its violation, but isn't current.
    let (report, output) = enforce(root, &[]);
    assert!(output.status.success(), "{report:#}");
    let verification = &report["projections"][0];
    assert_eq!(verification["enforcement"], "warn");
    assert_eq!(verification["exceptions"]["current"], false);
    assert_eq!(
        verification["exceptions"]["extractor"],
        json!({"extractor": "workspace-dependencies", "version": "1"})
    );
    let message = verification["exceptions"]["message"].as_str().unwrap();
    assert!(message.contains("re-record them with `projections enforce --record`"), "{message}");

    // Recording, without --add, writes the identity version the exceptions now hold for.
    let (report, output) = enforce(root, &["--record"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{report:#}{stderr}");
    assert!(
        stderr.contains("Recorded .github/projections/deps.rules.yaml: 0 removed, 0 moved, 0 lowered, 0 added.\n"),
        "{stderr}"
    );
    assert_eq!(rules_text(root), recorded_with("1"));
    let (report, output) = enforce(root, &[]);
    assert!(output.status.success(), "{report:#}");
    let verification = &report["projections"][0];
    assert_eq!(verification["enforcement"], "pass");
    assert_eq!(verification["exceptions"]["current"], true);
    assert!(verification["exceptions"].get("message").is_none(), "{report:#}");
}

#[test]
fn record_leaves_violations_an_entry_matches_but_rejects_for_a_person_to_decide() {
    let directory = repository(&[]);
    let root = directory.path();
    // Two violations from `ui`: `db`, and `reports`, which is named db too.
    let mut two = extraction(&[("ui", "db"), ("ui", "reports")]);
    two["entities"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "reports", "kind": "package", "label": "reports", "data": {"name": "db"}}));
    fs::write(root.join("extraction.json"), two.to_string()).unwrap();
    let budgeted = excepting(RULES, "{from: ui, max: 1, reason: One direct read while reports move.}");
    fs::write(root.join(".github/projections/deps.rules.yaml"), &budgeted).unwrap();
    git(root, &["commit", "--quiet", "-am", "Budget"]);

    // Even with --add, a violation an entry matches but doesn't accept gets no entry: a person decides it.
    let (report, output) = enforce(root, &["--record", "--add"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{report:#}{stderr}");
    assert!(
        stderr.contains("Recorded .github/projections/deps.rules.yaml: 0 removed, 0 moved, 0 lowered, 0 added.\n"),
        "{stderr}"
    );
    for to in ["db", "reports"] {
        let line = format!(
            "  ui-never-uses-db: `ui` depends on `{to}` directly (ui-never-uses-db). The UI never depends on the database directly. An entry matches it but doesn't accept it: /rules/0/exceptions/0 (2 violations on `ui`, more than the budget of 1). Decide by hand.\n"
        );
        assert!(stderr.contains(&line), "{line}{stderr}");
    }
    assert_eq!(rules_text(root), budgeted);
    let violations = report["projections"][0]["results"][0]["violations"].as_array().unwrap();
    assert_eq!(violations.len(), 2, "{report:#}");
    for violation in violations {
        assert_eq!(violation["rejectedBy"]["exception"], "/rules/0/exceptions/0");
    }
}

#[test]
fn record_refuses_a_rule_that_errs_and_leaves_the_file_as_it_was() {
    let directory = repository(&[("ui", "api")]);
    let root = directory.path();
    // The exception is stale, which recording would remove, but `data.name` is no list, so the second rule errs.
    let rules = format!(
        "{}  - id: names-are-lists\n    description: No package name lists db.\n    enforcement: required\n    values: {{select: {{kind: package}}, field: data.name, none-of: [db]}}\n",
        excepting(RULES, "{from: ui, to: db, reason: The UI reads reports directly until they move.}")
    );
    fs::write(root.join(".github/projections/deps.rules.yaml"), &rules).unwrap();
    git(root, &["commit", "--quiet", "-am", "Erring rule"]);
    let (report, output) = enforce(root, &["--record"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{report:#}{stderr}");
    assert_eq!(rules_text(root), rules);
    assert!(!stderr.contains("Recorded"), "{stderr}");
    let message = report["projections"][0]["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("Rule names-are-lists can't be recorded"), "{report:#}");
}

#[test]
fn check_runs_the_rule_tests_and_the_rules_and_show_all_carries_the_verification() {
    let directory = repository(&[("ui", "db")]);
    let root = directory.path();
    let output = cli(root, &["check", "-p", "deps", "--no-render", "--trust", "--json"]);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let steps = report["projections"][0]["steps"].as_array().unwrap();
    let step = |id: &str| {
        steps
            .iter()
            .find(|step| step["id"] == id)
            .unwrap_or_else(|| panic!("{id}: {report:#}"))
    };
    assert_eq!(step("rule-tests")["status"], "pass", "{report:#}");
    assert_eq!(step("rules")["status"], "fail");
    assert_eq!(step("rules")["verification"]["enforcement"], "fail");

    let output = cli(root, &["show", "--all", "--trust", "--json"]);
    let batch: Value = serde_json::from_slice(&output.stdout).unwrap();
    // The projection step reports the verification; extraction succeeded, so the batch doesn't fail.
    assert!(output.status.success());
    assert_eq!(batch["results"][0]["verification"]["enforcement"], "fail");

    // A rule test that expects the wrong thing fails the step, and says what the rule found.
    let wrong = TESTS.replace("{outcome: pass}", "{outcome: violation, violations: [{from: u, to: a}]}");
    fs::write(root.join(".github/projections/deps.rules.test.yaml"), wrong).unwrap();
    let output = cli(root, &["check", "-p", "deps", "--no-render", "--trust"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("fail Rule tests"), "{text}");
    assert!(
        text.contains("through the API: ui-never-uses-db: expected outcome \"violation\", got pass"),
        "{text}"
    );
}

/// An extraction whose `ui -> db` relationship cites `source` at `line`.
fn cited(source: &str, line: u64) -> Value {
    let mut extraction = extraction(&[("ui", "db")]);
    extraction["relationships"][0]["evidence"] = json!([
        {"kind": "model", "source": "app.Reports"},
        {"kind": "import", "source": source, "location": {"line": line}},
    ]);
    extraction
}

fn sarif(root: &Path, args: &[&str], name: &str) -> (Value, Output) {
    let mut all = args.to_vec();
    all.extend(["--trust", "--sarif", name]);
    let output = cli(root, &all);
    let log = fs::read_to_string(root.join(name)).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
    (serde_json::from_str(&log).unwrap(), output)
}

fn location(result: &Value) -> (&str, Option<u64>) {
    let location = &result["locations"][0]["physicalLocation"];
    (
        location["artifactLocation"]["uri"].as_str().unwrap(),
        location["region"]["startLine"].as_u64(),
    )
}

#[test]
fn sarif_puts_each_violation_on_the_code_its_evidence_cites_and_keeps_its_fingerprint_when_the_code_moves() {
    let directory = repository(&[]);
    let root = directory.path();
    fs::create_dir_all(root.join("ui/src")).unwrap();
    fs::write(root.join("ui/src/reports.ts"), "import {query} from 'db'\n").unwrap();
    fs::write(root.join("extraction.json"), cited("ui/src/reports.ts", 1).to_string()).unwrap();

    let (log, output) = sarif(root, &["enforce"], "first.sarif");
    assert_eq!(output.status.code(), Some(1));
    let run = &log["runs"][0];
    assert_eq!(log["version"], "2.1.0");
    assert_eq!(run["tool"]["driver"]["rules"][0]["id"], "deps/ui-never-uses-db");
    assert_eq!(run["tool"]["driver"]["rules"][0]["defaultConfiguration"]["level"], "error");
    let results = run["results"].as_array().unwrap();
    assert_eq!(results.len(), 1, "{log:#}");
    assert_eq!(results[0]["ruleId"], "deps/ui-never-uses-db");
    // The model label isn't a file, so the import is where it is.
    assert_eq!(location(&results[0]), ("ui/src/reports.ts", Some(1)));
    let fingerprint = results[0]["partialFingerprints"].clone();
    // The text says where, too.
    let text = String::from_utf8(cli(root, &["enforce", "--trust"]).stdout).unwrap();
    assert!(text.contains("        at ui/src/reports.ts:1\n"), "{text}");

    // Committed, and the code moved to another file and line: the same alert, as the projection step reports it.
    fs::create_dir_all(root.join("ui/lib")).unwrap();
    fs::rename(root.join("ui/src/reports.ts"), root.join("ui/lib/reporting.ts")).unwrap();
    fs::write(root.join("extraction.json"), cited("./ui/lib/reporting.ts", 7).to_string()).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "Move"]);
    let (log, output) = sarif(root, &["show", "--all", "HEAD"], "moved.sarif");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let result = &log["runs"][0]["results"][0];
    assert_eq!(location(result), ("ui/lib/reporting.ts", Some(7)));
    assert_eq!(result["partialFingerprints"], fingerprint);

    // Excepted, it is no result, and the alert closes.
    let excepted = format!("{RULES}    exceptions:\n      - {{from: ui, to: db, reason: Reports read the database until they move.}}\n");
    fs::write(root.join(".github/projections/deps.rules.yaml"), excepted).unwrap();
    let (log, output) = sarif(root, &["enforce"], "excepted.sarif");
    assert!(output.status.success());
    assert_eq!(log["runs"][0]["results"], json!([]));
}

#[cfg(unix)]
#[test]
fn a_violation_cited_through_a_symlink_is_at_the_file_it_links_to_in_the_working_tree_and_in_a_commit() {
    let directory = repository(&[]);
    let root = directory.path();
    fs::create_dir_all(root.join("ui/src")).unwrap();
    fs::write(root.join("ui/src/reports.ts"), "import {query} from 'db'\n").unwrap();
    std::os::unix::fs::symlink("src", root.join("ui/current")).unwrap();
    fs::write(root.join("extraction.json"), cited("ui/current/reports.ts", 1).to_string()).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "Link"]);
    for (revision, name) in [("working-tree", "tree.sarif"), ("HEAD", "commit.sarif")] {
        let (log, _) = sarif(root, &["enforce", revision], name);
        assert_eq!(
            location(&log["runs"][0]["results"][0]),
            ("ui/src/reports.ts", Some(1)),
            "{revision}"
        );
    }
}

#[cfg(unix)]
#[test]
fn symlinks_resolve_as_the_file_system_does_before_a_later_parent_and_never_leave_the_repository() {
    let directory = repository(&[]);
    let root = directory.path();
    fs::create_dir_all(root.join("real/deep")).unwrap();
    // Git keeps a directory only with a file in it.
    fs::write(root.join("real/deep/index.ts"), "\n").unwrap();
    fs::write(root.join("real/report.ts"), "import {query} from 'db'\n").unwrap();
    fs::write(root.join("report.ts"), "// Not this one.\n").unwrap();
    // `alias/..` is `real`, not the root: the link is followed first.
    std::os::unix::fs::symlink("real/deep", root.join("alias")).unwrap();
    fs::write(root.join("extraction.json"), cited("alias/../report.ts", 1).to_string()).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "Alias"]);
    for (revision, name) in [("working-tree", "tree.sarif"), ("HEAD", "commit.sarif")] {
        let (log, _) = sarif(root, &["enforce", revision], name);
        assert_eq!(location(&log["runs"][0]["results"][0]), ("real/report.ts", Some(1)), "{revision}");
    }

    // The working tree as it is, not as the index has it: a file replaced by a link, unstaged, is followed.
    fs::remove_file(root.join("report.ts")).unwrap();
    std::os::unix::fs::symlink("real/report.ts", root.join("report.ts")).unwrap();
    fs::write(root.join("extraction.json"), cited("report.ts", 1).to_string()).unwrap();
    let (log, _) = sarif(root, &["enforce"], "swapped.sarif");
    assert_eq!(location(&log["runs"][0]["results"][0]), ("real/report.ts", Some(1)));

    // A link out of the repository locates nothing: the violation is at its rule.
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.ts"), "\n").unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("out")).unwrap();
    fs::write(root.join("extraction.json"), cited("out/secret.ts", 1).to_string()).unwrap();
    let (log, _) = sarif(root, &["enforce"], "outside.sarif");
    assert_eq!(
        location(&log["runs"][0]["results"][0]),
        (".github/projections/deps.rules.yaml", Some(8))
    );
}

#[test]
fn rules_that_cant_be_read_are_reported_at_their_file_and_the_other_projections_still_enforced() {
    let directory = repository(&[("ui", "db")]);
    let root = directory.path();
    fs::write(
        root.join(".github/projections/other.json"),
        json!({"id": "other", "renderer": "graph", "extractor": {"command": ["node", "extract.mjs"]}}).to_string(),
    )
    .unwrap();
    fs::write(root.join(".github/projections/other.rules.yaml"), RULES).unwrap();
    fs::write(root.join(".github/projections/other.rules.yml"), RULES).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "Two rules files"]);
    for (args, name) in [(&["enforce"][..], "enforce.sarif"), (&["show", "--all", "HEAD"][..], "batch.sarif")] {
        let (log, _) = sarif(root, args, name);
        let results = log["runs"][0]["results"].as_array().unwrap();
        let summary: Vec<(&str, &str)> = results
            .iter()
            .map(|result| (result["ruleId"].as_str().unwrap(), location(result).0))
            .collect();
        assert_eq!(
            summary,
            [
                ("deps/ui-never-uses-db", ".github/projections/deps.rules.yaml"),
                ("unenforceable-rules", ".github/projections/other.rules.yaml"),
            ],
            "{args:?}"
        );
        assert!(results[1]["message"]["text"].as_str().unwrap().contains("more than one rules"));
    }
}

#[cfg(unix)]
#[test]
fn a_parent_after_a_missing_directory_a_file_or_a_dangling_link_locates_nothing() {
    let directory = repository(&[]);
    let root = directory.path();
    fs::write(root.join("report.ts"), "import {query} from 'db'\n").unwrap();
    fs::write(root.join("plain"), "\n").unwrap();
    std::os::unix::fs::symlink("nowhere", root.join("dangle")).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "Paths"]);
    for source in ["missing/../report.ts", "plain/../report.ts", "dangle/../report.ts"] {
        fs::write(root.join("extraction.json"), cited(source, 1).to_string()).unwrap();
        git(root, &["commit", "--quiet", "-am", source]);
        for revision in ["working-tree", "HEAD"] {
            let name = format!("{}-{revision}.sarif", source.split('/').next().unwrap());
            let (log, _) = sarif(root, &["enforce", revision], &name);
            // At its rule, not at the unrelated root `report.ts`.
            assert_eq!(
                location(&log["runs"][0]["results"][0]),
                (".github/projections/deps.rules.yaml", Some(8)),
                "{source} at {revision}"
            );
        }
    }
}

/// `enforce` with an input file, its exit status and its JSON document.
fn enforce_from(root: &Path, file: &str) -> (Option<i32>, Value, String) {
    let output = cli(root, &["enforce", "-p", "deps", "--from", file, "--json"]);
    let document = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    (output.status.code(), document, String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn from_takes_a_saved_extraction_or_extractor_output_and_any_other_file_is_an_input_error() {
    let directory = repository(&[("ui", "api")]);
    let root = directory.path();
    fs::write(
        root.join(".github/projections/other.json"),
        json!({"id": "other", "renderer": "graph", "extractor": {"command": ["node", "extract.mjs"]}}).to_string(),
    )
    .unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "Another projection"]);
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(root)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    for (id, file) in [("deps", "saved.json"), ("other", "other.json")] {
        let output = cli(root, &["show", "HEAD", "-p", id, "--trust", "--output", file]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }

    // A saved extraction, as show --output writes it, is judged as it was saved: its revision's, with its digest.
    let (status, report, stderr) = enforce_from(root, "saved.json");
    assert_eq!(status, Some(0), "{report:#}{stderr}");
    let saved: Value = serde_json::from_str(&fs::read_to_string(root.join("saved.json")).unwrap()).unwrap();
    let verification = &report["projections"][0];
    assert_eq!(verification["enforcement"], "pass");
    assert_eq!(verification["revision"], head.trim());
    assert_eq!(verification["extraction"]["digest"], saved["digest"]);
    assert_eq!(verification["extraction"]["canonicalInputs"], true);
    // show and check take it too, without running the extractor.
    let shown: Value =
        serde_json::from_str(&String::from_utf8(cli(root, &["show", "-p", "deps", "--from", "saved.json", "--json"]).stdout).unwrap())
            .unwrap();
    assert_eq!(shown["digest"], saved["digest"]);
    let output = cli(root, &["check", "-p", "deps", "--from", "saved.json", "--no-render", "--json"]);
    let checked: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(checked["projections"][0]["steps"][1]["status"], "pass", "{checked:#}");

    // Extractor output still works, and a real violation in it fails enforcement with status 1.
    fs::write(root.join("raw.json"), extraction(&[("ui", "db")]).to_string()).unwrap();
    let (status, report, _) = enforce_from(root, "raw.json");
    assert_eq!(status, Some(1), "{report:#}");
    assert_eq!(report["format"], "projections.enforce");
    assert_eq!(report["enforcement"], "fail");
    assert_eq!(report["projections"][0]["extraction"]["canonicalInputs"], false);

    // The saved extraction is judged by its commit's rules, not the working tree's; extractor output by the working
    // tree's.
    let forbidding_api = RULES.replace("to: {name: db}", "to: {name: api}");
    fs::write(root.join(".github/projections/deps.rules.yaml"), &forbidding_api).unwrap();
    let (status, report, stderr) = enforce_from(root, "saved.json");
    assert_eq!(status, Some(0), "{report:#}{stderr}");
    fs::write(root.join("raw.json"), extraction(&[("ui", "api")]).to_string()).unwrap();
    assert_eq!(enforce_from(root, "raw.json").0, Some(1));
    fs::write(root.join(".github/projections/deps.rules.yaml"), RULES).unwrap();
    // A commit this clone doesn't have has no rules to read, and says so.
    let mut elsewhere = saved.clone();
    for field in ["commit", "ref"] {
        elsewhere["provenance"]["revision"][field] = json!("0".repeat(40));
    }
    fs::write(root.join("elsewhere.json"), elsewhere.to_string()).unwrap();
    let output = cli(root, &["enforce", "-p", "deps", "--from", "elsewhere.json"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Read the rules of commit 0000000000"), "{stderr}");

    // show takes a saved comparison of the projection -p names, and no other's.
    let output = cli(
        root,
        &["compare", "HEAD~1..HEAD", "-p", "deps", "--trust", "--output", "compared.json"],
    );
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(cli(root, &["show", "-p", "deps", "--from", "compared.json"]).status.success());
    assert_eq!(
        cli(root, &["show", "-p", "other", "--from", "compared.json"]).status.code(),
        Some(2)
    );

    // Every file enforce can't judge is an input error: status 2 and a projections.error document, never an
    // enforcement that fails; its message names what --from takes.
    let mut edited = saved.clone();
    edited["extraction"]["entities"][0]["label"] = json!("edited");
    fs::write(root.join("edited.json"), edited.to_string()).unwrap();
    fs::write(root.join("garbage.json"), "not an extraction\n").unwrap();
    fs::write(root.join("unknown.json"), r#"{"format": "projections.unknown"}"#).unwrap();
    for (file, reason) in [
        ("edited.json", "Extraction digest mismatch"),
        ("other.json", "it is projection other's, not deps's"),
        ("garbage.json", "it is not JSON"),
        ("unknown.json", "its format, projections.unknown, is none of those"),
        ("missing.json", "missing.json"),
    ] {
        let (status, document, stderr) = enforce_from(root, file);
        assert_eq!(status, Some(2), "{file}: {document:#}{stderr}");
        assert_eq!(document["format"], "projections.error", "{file}");
        assert_eq!(document["error"]["code"], "INVALID_INPUT", "{file}");
        let message = document["error"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{file}: {message}");
        assert!(
            message.contains("a projections.extraction document, as projections show --output writes it, or extractor output"),
            "{message}"
        );
        assert!(stderr.contains(reason), "{file}: {stderr}");
        let output = cli(root, &["check", "-p", "deps", "--from", file, "--no-render", "--json"]);
        if file != "edited.json" {
            assert_eq!(
                output.status.code(),
                Some(2),
                "check {file}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
    // Presenting and comparing take a hand-edited extraction with its projection named, as extractor output.
    let shown: Value =
        serde_json::from_str(&String::from_utf8(cli(root, &["show", "-p", "deps", "--from", "edited.json", "--json"]).stdout).unwrap())
            .unwrap();
    assert_eq!(shown["extraction"]["entities"][0]["label"], "edited");
    assert_eq!(shown["provenance"]["reproducibility"], "unknown");
    // And with the wrong projection named, show and compare fail as enforce does.
    for args in [
        &["show", "-p", "deps", "--from", "other.json"][..],
        &[
            "compare",
            "-p",
            "deps",
            "--before-extraction",
            "saved.json",
            "--after-extraction",
            "other.json",
        ],
    ] {
        let output = cli(root, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("not deps's"), "{args:?}");
    }
}
