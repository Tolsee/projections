use super::{Recording, Undecided, record};
use crate::structural::{Completeness, Recorded, Rules};
use serde_json::{Value, json};

fn entity(id: &str, kind: &str, data: Value) -> Value {
    json!({"id": id, "kind": kind, "label": id, "data": data})
}

fn package(id: &str) -> Value {
    entity(id, "package", json!({}))
}

fn relationship(from: &str, to: &str, kind: &str) -> Value {
    json!({"id": format!("{kind}:{from}->{to}"), "kind": kind, "from": from, "to": to})
}

fn extraction(entities: Vec<Value>, relationships: Vec<Value>) -> Value {
    json!({"protocolVersion": 0, "schema": "graph/v0", "entities": entities, "relationships": relationships})
}

/// `entity` with `previous` as its previous ID, as a definition's `correspondence` declares.
fn renamed(mut entity: Value, previous: &str) -> Value {
    entity["previousIds"] = json!([previous]);
    entity
}

fn recorded(text: &str, extraction: &Value, add: bool) -> Recording {
    record(text, extraction, Completeness::default(), None, add).unwrap_or_else(|(_, failure)| panic!("{failure:?}"))
}

/// What enforcing `text` against `extraction` concludes, as current, canonical exceptions.
fn enforced(text: &str, extraction: &Value) -> Value {
    let options = crate::structural::Options {
        canonical_inputs: true,
        ..Default::default()
    };
    Rules::from_yaml(text)
        .unwrap_or_else(|failure| panic!("{failure:?}\n{text}"))
        .enforce(extraction, Completeness::default(), options)
        .unwrap()
}

const RULES: &str = "format: projections.rules
version: 0
rules:
  # The layering.
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      # Kept: still true.
      - from: a
        to: b
        reason: Kept.
      # Gone.
      - from: c
        to: d
        reason: >-
          A reason over
          two lines.
      - {from: 'workspace:old', to: e, reason: Moves with its reason.}
      - from: f
        max: 5
        reason: Counted.
      - from: s
        to: t
        via: {kind: bundles}
        reason: Only when bundled.
  - id: capabilities
    description: Capabilities.
    enforcement: required
    values: {select: {kind: crate}, field: data.capabilities, none-of: [fs]}
    exceptions:
      - entity: x
        field: data.capabilities
        value: fs
        reason: Gone too.
";

fn layered() -> Value {
    let packages = ["a", "b", "e", "f", "g", "h", "q", "@scope/r", "s", "t"].map(package);
    extraction(
        packages
            .into_iter()
            .chain([
                renamed(package("workspace:new"), "workspace:old"),
                entity("y", "crate", json!({"capabilities": ["fs"]})),
            ])
            .collect(),
        vec![
            relationship("a", "b", "depends"),
            relationship("workspace:new", "e", "depends"),
            relationship("f", "g", "depends"),
            relationship("f", "h", "depends"),
            relationship("q", "@scope/r", "depends"),
            relationship("s", "t", "depends"),
        ],
    )
}

#[test]
fn recording_removes_moves_lowers_and_adds_keeping_comments_and_order() {
    let extractor = Recorded {
        extractor: "workspace-dependencies".into(),
        version: "1".into(),
    };
    let recording = record(RULES, &layered(), Completeness::default(), Some(&extractor), true).unwrap();
    assert_eq!(
        (recording.removed, recording.moved, recording.lowered, recording.added),
        (2, 1, 1, 2)
    );
    assert_eq!(
        recording.undecided,
        [Undecided {
            rule: "layers".into(),
            message: "`s` depends on `t` directly (layers). Layers.".into(),
            exception: "/rules/0/exceptions/4".into(),
            why: "a relationship of the violation is outside the entry's `via`".into(),
        }]
    );
    assert_eq!(
        recording.text,
        "format: projections.rules
version: 0
recorded-with: {extractor: workspace-dependencies, version: '1'}
rules:
  # The layering.
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      # Kept: still true.
      - from: a
        to: b
        reason: Kept.
      - {from: workspace:new, to: e, reason: Moves with its reason.}
      - from: f
        max: 2
        reason: Counted.
      - from: s
        to: t
        via: {kind: bundles}
        reason: Only when bundled.
      - from: q
        to: '@scope/r'
        reason: ''
  - id: capabilities
    description: Capabilities.
    enforcement: required
    values: {select: {kind: crate}, field: data.capabilities, none-of: [fs]}
    exceptions:
      - entity: y
        field: data.capabilities
        value: fs
        reason: ''
"
    );
}

#[test]
fn recording_without_add_pays_down_only_and_updates_the_identity_version() {
    let rules = RULES.replace(
        "version: 0\n",
        "version: 0\nrecorded-with: {extractor: workspace-dependencies, version: '1'}\n",
    );
    let extractor = Recorded {
        extractor: "workspace-dependencies".into(),
        version: "2".into(),
    };
    let recording = record(&rules, &layered(), Completeness::default(), Some(&extractor), false).unwrap();
    assert_eq!(recording.added, 0);
    assert!(
        recording
            .text
            .contains("recorded-with: {extractor: workspace-dependencies, version: '2'}")
    );
    // Removing a rule's only exception removes its `exceptions` key, so the file still reads.
    assert!(recording.text.ends_with("none-of: [fs]}\n"), "{}", recording.text);
    assert!(!recording.text.contains("reason: ''"));
}

/// `recorded-with` says what the IDs exceptions name mean, so recording writes it when it writes IDs (adds or moves an
/// entry) and keeps an existing one current, but a paydown that only removes entries or lowers budgets doesn't add it:
/// that diff is only the debt paid.
#[test]
fn recording_adds_recorded_with_only_when_it_writes_ids() {
    let extractor = Recorded {
        extractor: "workspace-dependencies".into(),
        version: "1".into(),
    };
    let line = "recorded-with: {extractor: workspace-dependencies, version: '1'}\n";
    let paid_down = "format: projections.rules
version: 0
rules:
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      - {from: a, to: b, reason: Kept.}
      - {from: c, to: d, reason: Paid.}
      - {from: f, max: 5, reason: Counted.}
";
    let current = extraction(
        ["a", "b", "f", "g"].map(package).into(),
        vec![relationship("a", "b", "depends"), relationship("f", "g", "depends")],
    );
    let recording = record(paid_down, &current, Completeness::default(), Some(&extractor), false).unwrap();
    assert_eq!((recording.removed, recording.lowered), (1, 1));
    assert!(!recording.text.contains("recorded-with"), "{}", recording.text);

    // Nothing to record at all: the file is unchanged.
    let clean = "format: projections.rules\nversion: 0\nrules:\n  - id: layers\n    description: Layers.\n    enforcement: required\n    never: {select: {from: {kind: package}}, reach: direct}\n";
    let recording = record(
        clean,
        &extraction(vec![package("a")], vec![]),
        Completeness::default(),
        Some(&extractor),
        true,
    )
    .unwrap();
    assert_eq!(recording.text, clean);

    // Adding an entry writes IDs, so it records what they mean.
    let recording = record(clean, &current, Completeness::default(), Some(&extractor), true).unwrap();
    assert_eq!(recording.added, 2);
    assert!(recording.text.contains(line), "{}", recording.text);

    // A file that already records one keeps it current, even through a paydown.
    let recorded = paid_down.replace(
        "version: 0\n",
        "version: 0\nrecorded-with: {extractor: workspace-dependencies, version: '0'}\n",
    );
    let recording = record(&recorded, &current, Completeness::default(), Some(&extractor), false).unwrap();
    assert!(recording.text.contains(line), "{}", recording.text);
}

#[test]
fn recording_refuses_a_partially_covered_or_erring_evaluation() {
    let partial = Completeness::parse(&json!({"entities": {"crate": "partial"}})).unwrap();
    let (diagnostics, failure) = record(RULES, &layered(), partial, None, false).unwrap_err();
    assert!(!diagnostics);
    assert_eq!(failure[0].message, "Rule layers can't be recorded: its coverage is partial");
    let mut erring = layered();
    erring["entities"][11]["data"]["capabilities"] = json!("fs");
    assert!(record(RULES, &erring, Completeness::default(), None, false).is_err());
}

// The renamed-item, flow-entry, cycle-members and same-identity-version tests below are #619's
// (packages/cli/src/record/tests.rs), adapted from hand-written verification JSON to extractions the evaluator judges.

/// One `never` rule whose only entry the extraction declares renamed, `workspace:old` to `workspace:new`.
const RENAMED_ENDS: &str = "format: projections.rules
version: 0
rules:
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      - from: workspace:old
        to: e
        reason: Moves with its reason.
";

fn renamed_ends(relationships: &[(&str, &str)]) -> Value {
    let mut entities: Vec<Value> = ["e", "z"].map(package).into_iter().collect();
    entities.push(renamed(package("workspace:new"), "workspace:old"));
    extraction(
        entities,
        relationships.iter().map(|(from, to)| relationship(from, to, "depends")).collect(),
    )
}

#[test]
fn recording_with_add_adds_a_new_violation_on_a_renamed_item_beside_the_moved_entry() {
    let recording = recorded(RENAMED_ENDS, &renamed_ends(&[("workspace:new", "e"), ("workspace:new", "z")]), true);
    assert_eq!((recording.removed, recording.moved, recording.added), (0, 1, 1));
    assert!(
        recording.text.ends_with(
            "      - from: workspace:new
        to: e
        reason: Moves with its reason.
      - from: workspace:new
        to: z
        reason: ''
"
        ),
        "{}",
        recording.text
    );
}

#[test]
fn recording_with_add_adds_a_new_violation_whose_target_is_a_renamed_item() {
    // The renamed ID as another violation's `to` doesn't make the moved entry cover it.
    let recording = recorded(RENAMED_ENDS, &renamed_ends(&[("workspace:new", "e"), ("z", "workspace:new")]), true);
    assert_eq!((recording.moved, recording.added), (1, 1));
    assert!(
        recording
            .text
            .ends_with("      - from: z\n        to: workspace:new\n        reason: ''\n"),
        "{}",
        recording.text
    );
}

#[test]
fn recording_moves_every_renamed_id_of_a_flow_entry() {
    let rules = RENAMED_ENDS.replace(
        "      - from: workspace:old\n        to: e\n        reason: Moves with its reason.\n",
        "      - {from: 'workspace:old', to: workspace:old, reason: Both ends move.}\n",
    );
    let recording = recorded(&rules, &renamed_ends(&[("workspace:new", "workspace:new")]), true);
    assert_eq!((recording.moved, recording.added), (1, 0));
    assert!(
        recording
            .text
            .ends_with("      - {from: workspace:new, to: workspace:new, reason: Both ends move.}\n"),
        "{}",
        recording.text
    );
}

#[test]
fn recording_keeps_a_moved_cycles_members_sorted() {
    let rules = "format: projections.rules
version: 0
rules:
  - id: acyclic
    description: Acyclic.
    enforcement: required
    no-cycles: {select: {via: {kind: depends}}}
    exceptions:
      - members: [workspace:nz, workspace:old]
        reason: A known cycle.
";
    // `workspace:new` sorts before `workspace:nz`, though `workspace:old` sorted after it.
    let cycle = extraction(
        vec![package("workspace:nz"), renamed(package("workspace:new"), "workspace:old")],
        vec![
            relationship("workspace:nz", "workspace:new", "depends"),
            relationship("workspace:new", "workspace:nz", "depends"),
        ],
    );
    let recording = recorded(rules, &cycle, true);
    assert_eq!((recording.moved, recording.added), (1, 0));
    assert!(
        recording.text.contains("      - members: [workspace:new, workspace:nz]\n"),
        "{}",
        recording.text
    );
    assert_eq!(enforced(&recording.text, &cycle)["enforcement"], "pass");
}

#[test]
fn recording_against_the_identity_version_already_recorded_changes_nothing() {
    let rules = RENAMED_ENDS
        .replace(
            "version: 0\n",
            "version: 0\nrecorded-with: {extractor: workspace-dependencies, version: '1'}\n",
        )
        .replace("workspace:old", "workspace:new");
    let extractor = Recorded {
        extractor: "workspace-dependencies".into(),
        version: "1".into(),
    };
    let recording = record(
        &rules,
        &renamed_ends(&[("workspace:new", "e")]),
        Completeness::default(),
        Some(&extractor),
        true,
    )
    .unwrap();
    assert_eq!(recording.text, rules);
}

const BUDGETED: &str = "format: projections.rules
version: 0
rules:
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      - from: workspace:old
        max: 3
        reason: Paying down.
";

#[test]
fn recording_lowers_a_moved_budget_to_the_violations_it_will_cover() {
    let budgeted = renamed_ends(&[("workspace:new", "e"), ("workspace:new", "z")]);
    let recording = recorded(BUDGETED, &budgeted, true);
    assert_eq!((recording.moved, recording.lowered, recording.added), (1, 1, 0));
    assert!(
        recording
            .text
            .ends_with("      - from: workspace:new\n        max: 2\n        reason: Paying down.\n"),
        "{}",
        recording.text
    );
    assert_eq!(enforced(&recording.text, &budgeted)["enforcement"], "pass");
}

#[test]
fn recording_moves_an_exceeded_budget_and_leaves_its_violations_to_a_person() {
    let rules = BUDGETED.replace("max: 3", "max: 1");
    let recording = recorded(&rules, &renamed_ends(&[("workspace:new", "e"), ("workspace:new", "z")]), true);
    assert_eq!((recording.moved, recording.lowered, recording.added), (1, 0, 0));
    assert_eq!(recording.undecided.len(), 2);
    assert_eq!(
        recording.undecided[0].why,
        "2 violations on `workspace:new`, more than the budget of 1"
    );
}

#[test]
fn a_renamed_budget_that_would_clash_with_an_entry_is_removed_rather_than_moved() {
    // Moved, the budget would stand beside the exact entry on `workspace:new`, which no file may hold.
    let rules = BUDGETED.replace(
        "        reason: Paying down.\n",
        "        reason: Paying down.\n      - from: workspace:new\n        to: e\n        reason: Allowed.\n",
    );
    let clashing = renamed_ends(&[("workspace:new", "e"), ("workspace:new", "z")]);
    assert_eq!(enforced(&rules, &clashing)["results"][0]["movedExceptions"], json!([]));
    let recording = recorded(&rules, &clashing, true);
    assert_eq!((recording.removed, recording.moved, recording.added), (1, 0, 1));
    let rewritten = recording.text.replace("reason: ''", "reason: Recorded.");
    assert_eq!(enforced(&rewritten, &clashing)["enforcement"], "pass", "{rewritten}");
}

#[test]
fn recording_reorders_quoted_cycle_members_whole() {
    let rules = "format: projections.rules
version: 0
rules:
  - id: acyclic
    description: Acyclic.
    enforcement: required
    no-cycles: {select: {via: {kind: depends}}}
    exceptions:
      - members: [a, 'b''c']
        reason: A known cycle.
";
    // Renamed `a` to `z`, the quoted member sorts first.
    let cycle = extraction(
        vec![package("b'c"), renamed(package("z"), "a")],
        vec![relationship("b'c", "z", "depends"), relationship("z", "b'c", "depends")],
    );
    let recording = recorded(rules, &cycle, true);
    assert_eq!((recording.moved, recording.added), (1, 0));
    assert!(recording.text.contains("      - members: ['b''c', z]\n"), "{}", recording.text);
    assert_eq!(enforced(&recording.text, &cycle)["enforcement"], "pass");
}

#[test]
fn a_quoted_scalar_ends_at_its_closing_quote() {
    use super::text::quoted_length;
    assert_eq!(quoted_length("'b''c', z]"), Some(6));
    assert_eq!(quoted_length("''''"), Some(4));
    assert_eq!(quoted_length(r#""a\"b", c"#), Some(6));
    assert_eq!(quoted_length(r#""a\\", c"#), Some(5));
    assert_eq!(quoted_length("'open"), None);
}

#[test]
fn recording_deletes_an_entry_with_its_own_comments_and_adds_exceptions_to_a_rule_without_them() {
    let rules = "format: projections.rules
version: 0
rules:
- id: layers
  description: Layers.
  enforcement: required
  never: {select: {from: {kind: package}}, reach: direct}
  exceptions:
    - from: a
    # Between its keys, at the dash's indentation.
      to: b
      reason: Stale.
      # After its keys, indented past the dash: its own.
    # Above the next entry: that entry's.
    - from: c
      to: d
      reason: Kept.
- id: plain
  description: No exceptions yet.
  enforcement: required
  never: {select: {from: {kind: crate}}, reach: direct}
";
    let crates = [entity("x", "crate", json!({})), entity("y", "crate", json!({}))];
    let packages = ["a", "b", "c", "d"].map(package);
    let current = extraction(
        packages.into_iter().chain(crates).collect(),
        vec![relationship("c", "d", "depends"), relationship("x", "y", "depends")],
    );
    let recording = recorded(rules, &current, true);
    assert_eq!((recording.removed, recording.added), (1, 1));
    assert_eq!(
        recording.text,
        "format: projections.rules
version: 0
rules:
- id: layers
  description: Layers.
  enforcement: required
  never: {select: {from: {kind: package}}, reach: direct}
  exceptions:
    # Above the next entry: that entry's.
    - from: c
      to: d
      reason: Kept.
- id: plain
  description: No exceptions yet.
  enforcement: required
  never: {select: {from: {kind: crate}}, reach: direct}
  exceptions:
    - from: x
      to: y
      reason: ''
"
    );
}

#[test]
fn recording_adds_below_a_removed_one_line_entry_not_below_the_line_after_it() {
    let rules = "format: projections.rules
version: 0
rules:
  - id: layers
    description: Layers.
    enforcement: required
    never: {select: {from: {kind: package}}, reach: direct}
    exceptions:
      - {from: a, to: b, reason: Kept.}
      - {from: c, to: d, reason: Stale.}
  - id: next
    description: Next.
    enforcement: required
    never: {select: {from: {kind: crate}}, reach: direct}
";
    let current = extraction(
        ["a", "b", "c", "d", "q", "r"].map(package).into(),
        vec![relationship("a", "b", "depends"), relationship("q", "r", "depends")],
    );
    let recording = recorded(rules, &current, true);
    assert_eq!(
        recording.text,
        rules.replace(
            "      - {from: c, to: d, reason: Stale.}\n",
            "      - from: q\n        to: r\n        reason: ''\n"
        )
    );
}

#[test]
fn recording_refuses_to_move_an_id_written_as_a_block_scalar() {
    let rules = RENAMED_ENDS.replace("      - from: workspace:old\n", "      - from: >-\n          workspace:old\n");
    let (diagnostics, failure) = record(
        &rules,
        &renamed_ends(&[("workspace:new", "e")]),
        Completeness::default(),
        None,
        false,
    )
    .unwrap_err();
    assert!(!diagnostics);
    assert_eq!(
        failure[0].message,
        "The value at /rules/0/exceptions/0/from is a block scalar; change it by hand"
    );
}
