use super::{batch_item, enforce, overall, painted_enforce, rule_outcome, verification};
use crate::colour::Paint;
use serde_json::{Value, json};

/// A failing verification with one result of each outcome, and every note a verification can carry.
fn failing() -> Value {
    json!({
        "projection": "layers",
        "rules": {"path": ".github/projections/layers.rules.yaml"},
        "enforcement": "fail",
        "exceptions": {"message": "The exceptions were recorded with workspace-dependencies 1."},
        "extraction": {"canonicalInputs": false},
        "selectors": {"apps": {"unmatchedGlobs": [{"field": "data.path", "glob": "apps/**"}]}},
        "results": [
            {
                "rule": "layering", "level": "required", "enforcement": "fail", "outcome": "violation",
                "unexcepted": 1, "excepted": 1, "selected": 3,
                "violations": [
                    {"message": "ui depends on db.", "location": {"path": "ui/src/reports.ts", "line": 12}, "rejectedBy": {"exception": "/rules/0/exceptions/1", "why": "its via differs"}},
                    {"message": "api depends on db.", "exception": "/rules/0/exceptions/0"},
                ],
                "staleExceptions": ["/rules/0/exceptions/2", "/rules/0/exceptions/3"],
                "movedExceptions": [{"exception": "/rules/0/exceptions/3", "renames": {"a": "b", "workspace:old": "workspace:new"}}],
                "looseExceptions": ["/rules/0/exceptions/4"],
            },
            {
                "rule": "size", "level": "advisory", "enforcement": "warn", "outcome": "violation",
                "unexcepted": 1, "excepted": 0, "selected": 2,
                "violations": [{"message": "x is big."}, {"message": "y is big.", "location": {"path": "y/package.json"}}],
            },
            {"rule": "broken", "level": "required", "enforcement": "fail", "outcome": "error", "error": "No field data.size"},
            {"rule": "complete", "level": "required", "enforcement": "warn", "outcome": "inconclusive", "missing": ["kind package", "field data.path"]},
            {"rule": "clean", "level": "required", "enforcement": "pass", "outcome": "pass", "selected": 4},
        ],
    })
}

const FAILING: &str = "✗ layers (.github/projections/layers.rules.yaml): fail
  ! The exceptions were recorded with workspace-dependencies 1.
  Note: the extraction wasn't made with the definition's own inputs, so no exception is found stale or loose.
  ! Selector `apps`: `data.path` apps/** matched nothing.
  ✗ layering [required] violation, 1 stale exception, 1 moved exception, 1 loose budget: 1 unexcepted, 1 excepted of 3 selected
      ✗ ui depends on db.
        at ui/src/reports.ts:12
        The entry at /rules/0/exceptions/1 matches but doesn't accept it: its via differs.
      ✗ The exception at /rules/0/exceptions/2 matches no violation: the debt it recorded is gone, so remove it (projections enforce --record).
      ✗ The exception at /rules/0/exceptions/3 names items the extraction declares renamed (a → b, workspace:old → workspace:new); projections enforce --record moves it, keeping its reason.
      ✗ The budget at /rules/0/exceptions/4 is above the violations it covers: lower it (projections enforce --record).
      · api depends on db. (excepted at /rules/0/exceptions/0)
  ! size [advisory] violation: 1 unexcepted, 0 excepted of 2 selected
      ! x is big.
      ! y is big.
        at y/package.json
  ✗ broken [required] error: No field data.size
  ! complete [required] inconclusive: kind package; field data.path
  ✓ clean [required] pass (4 selected)
";

fn passing() -> Value {
    json!({
        "projection": "api",
        "rules": {"path": ".github/projections/api.rules.yaml"},
        "enforcement": "pass",
        "extraction": {"canonicalInputs": true},
        "results": [{"rule": "clean", "level": "required", "enforcement": "pass", "outcome": "pass", "selected": 0}],
    })
}

const PASSING: &str = "✓ api (.github/projections/api.rules.yaml): pass
  ✓ clean [required] pass (0 selected)
";

#[test]
fn a_verification_lists_each_rule_unexcepted_violations_first_then_what_its_exceptions_need() {
    assert_eq!(verification(&failing()), FAILING);
    assert_eq!(verification(&passing()), PASSING);
}

#[test]
fn a_warning_verification_is_marked_as_one() {
    let mut warning = passing();
    warning["enforcement"] = json!("warn");
    assert!(verification(&warning).starts_with("! api (.github/projections/api.rules.yaml): warn\n"));
}

#[test]
fn a_batch_result_carries_its_verification_and_why_rules_couldnt_be_enforced() {
    let diagnostics = json!([{"message": "The rules file doesn't parse."}, {"message": "Its tests don't either."}]);
    assert_eq!(
        batch_item(&json!({"verification": passing(), "verificationDiagnostics": diagnostics})),
        format!(
            "{PASSING}Structural rules couldn't be enforced: The rules file doesn't parse.\nStructural rules couldn't be enforced: Its tests don't either.\n"
        )
    );
    assert_eq!(
        batch_item(&json!({"verificationDiagnostics": [{"message": "No rules."}]})),
        "Structural rules couldn't be enforced: No rules.\n"
    );
    assert_eq!(batch_item(&json!({})), "");
}

#[test]
fn an_enforcement_lists_each_projection_or_why_it_failed_and_counts_them() {
    let document = json!({"enforcement": "fail", "projections": [
        failing(),
        {"projection": "gone", "error": {"message": "Projection gone has no rules."}},
    ]});
    assert_eq!(
        enforce(&document),
        format!("{FAILING}✗ gone: Projection gone has no rules.\n\nStructural verification: fail (2 projections)\n")
    );
    assert_eq!(
        enforce(&json!({"enforcement": "pass", "projections": [passing()]})),
        format!("{PASSING}\nStructural verification: pass (1 projection)\n")
    );
    assert_eq!(
        enforce(&json!({"enforcement": "pass", "projections": []})),
        "\nStructural verification: pass (0 projections)\n"
    );
}

#[test]
fn a_rule_outcome_agrees_with_its_mark_and_names_the_exceptions_that_fail_it() {
    let result = |outcome: &str, unexcepted: u64, stale: Value| json!({"outcome": outcome, "unexcepted": unexcepted, "staleExceptions": stale, "movedExceptions": [], "looseExceptions": []});
    // Nothing violates the rule, but its exception is stale: it fails, so it doesn't read `pass`.
    assert_eq!(
        rule_outcome(&result("pass", 0, json!(["/rules/0/exceptions/0"]))),
        "1 stale exception"
    );
    assert_eq!(rule_outcome(&result("pass", 0, json!(["/a", "/b"]))), "2 stale exceptions");
    assert_eq!(rule_outcome(&result("pass", 0, json!([]))), "pass");
    // Every violation excepted: it passes, so it doesn't read `violation`.
    assert_eq!(rule_outcome(&result("violation", 0, json!([]))), "excepted");
    assert_eq!(rule_outcome(&result("violation", 2, json!([]))), "violation");
    let stale = json!({"projection": "layers", "rules": {"path": "r.yaml"}, "enforcement": "fail", "results": [{
        "rule": "layering", "level": "required", "enforcement": "fail", "outcome": "pass", "selected": 11, "violations": [],
        "unexcepted": 0, "staleExceptions": ["/rules/0/exceptions/0"], "movedExceptions": [], "looseExceptions": [],
    }]});
    assert!(verification(&stale).contains(
        "\n  ✗ layering [required] 1 stale exception (11 selected)\n      ✗ The exception at /rules/0/exceptions/0 matches no violation"
    ));
}

#[test]
fn an_enforcement_is_coloured_only_when_asked() {
    let document = json!({"enforcement": "fail", "projections": [failing()]});
    let painted = painted_enforce(&document, Paint::COLOUR);
    assert!(painted.starts_with("\x1b[31m✗\x1b[0m layers (.github/projections/layers.rules.yaml): \x1b[31mfail\x1b[0m\n"));
    assert!(painted.contains("      \x1b[2m· api depends on db. (excepted at /rules/0/exceptions/0)\x1b[0m\n"));
    assert!(painted.contains("  \x1b[33m!\x1b[0m size [advisory]"));
    assert!(painted.ends_with("Structural verification: \x1b[31mfail\x1b[0m (1 projection)\n"));
    assert_eq!(painted_enforce(&document, Paint::PLAIN), enforce(&document));
    assert!(!enforce(&document).contains('\x1b'));
}

#[test]
fn several_enforcements_fail_when_any_fails_else_warn_when_any_warns() {
    assert_eq!(overall(&["pass", "warn", "fail", "pass"]), "fail");
    assert_eq!(overall(&["pass", "warn", "pass"]), "warn");
    assert_eq!(overall(&["pass", "pass"]), "pass");
    assert_eq!(overall(&[]), "pass");
}
