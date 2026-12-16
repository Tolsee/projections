//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's conventions composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its passes are the
//! example the README's "Extending" section shows.

use projections_extractor_agentic_workflows::{PASS_CAPABILITIES, Pass, Passes, defaults, extract, finding};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Map, Value, json};
use std::fs;

/// What the team's agents may reach: gh-aw's `defaults`, the GitHub ecosystem and the team's own domain.
const ALLOWED: &[&str] = &["defaults", "github", "*.acme.dev"];

/// The workflows of the team's repository: one within its allowlist, one that reaches further on its own and through a
/// shared import, and one without an owner.
const WORKFLOWS: &[(&str, &str)] = &[
    (
        ".github/workflows/triage.md",
        "---\non:\n  issues:\n    types: [opened]\nmetadata:\n  owner: platform-team\nnetwork:\n  allowed: [defaults, github, '*.acme.dev']\nsafe-outputs:\n  add-labels:\n    allowed: [bug, question]\n---\nLabel new issues.\n",
    ),
    (
        ".github/workflows/scraper.md",
        "---\non: daily\nmetadata:\n  owner: data-team\nnetwork:\n  allowed: [defaults, '*.example.com']\nimports: [shared/telemetry.md]\nsafe-outputs:\n  create-issue:\n---\nCollect prices.\n",
    ),
    (
        ".github/workflows/shared/telemetry.md",
        "---\nnetwork:\n  allowed: ['*.sentry.io']\n---\n",
    ),
    (".github/workflows/legacy.md", "---\non: push\n---\nAn old workflow.\n"),
];

/// Each workflow names its owning team in gh-aw's free-form `metadata.owner`, which each workflow then shows.
fn owners() -> Pass {
    Pass::new("owners", |workflows| {
        for workflow in &mut workflows.workflows {
            if let Some(owner) = workflow.front.get("metadata").and_then(|metadata| metadata.get("owner")) {
                workflow.data.insert("owner".into(), owner.clone());
            }
        }
        Ok(())
    })
}

/// A workflow whose network reaches beyond the team's allowlist, on its own or through what it imports, is flagged,
/// naming each domain and the import it came from.
fn allowlist() -> Pass {
    Pass::new("allowlist", |workflows| {
        for workflow in &mut workflows.workflows {
            let capabilities = &workflow.capabilities;
            let beyond: Vec<String> = capabilities
                .allowed
                .iter()
                .filter(|domain| !ALLOWED.contains(&domain.as_str()))
                .map(|domain| match capabilities.sources.get(&format!("network:{domain}")) {
                    Some(imports) => format!("`{domain}` (from {})", imports.iter().cloned().collect::<Vec<_>>().join(", ")),
                    None => format!("`{domain}`"),
                })
                .collect();
            if !beyond.is_empty() {
                let message = format!("Its network reaches beyond the team's allowlist: {}.", beyond.join(", "));
                workflow.findings.push(finding("network-beyond-allowlist", message));
            }
        }
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_CAPABILITIES, [owners(), allowlist()])
}

/// The extraction `passes` make of the team's repository.
fn collect(passes: Passes) -> anyhow::Result<Value> {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in WORKFLOWS {
        let file = root.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let definition = json!({"id": "agentic-workflows", "extractor": "github-agentic-workflows", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(repository_files(root.path()).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes))
}

fn by_id(extraction: &Value, field: &str) -> Map<String, Value> {
    extraction[field]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["id"].as_str().unwrap().to_owned(), item.clone()))
        .collect()
}

#[test]
fn a_teams_conventions_compose_on_the_built_in() {
    let built_in = collect(defaults()).unwrap();
    let extended = collect(compose()).unwrap();
    let entities = by_id(&extended, "entities");
    let data = |name: &str| &entities[&format!("workflow:.github/workflows/{name}.md")]["data"];

    // Each workflow with an owner shows it.
    assert_eq!(data("triage")["owner"], "platform-team");
    assert_eq!(data("scraper")["owner"], "data-team");
    assert_eq!(data("legacy").get("owner"), None);
    // The scraper reaches beyond the allowlist on its own and through its import; the others don't.
    let flagged = |name: &str| -> Vec<Value> {
        let findings = data(name)["findings"].as_array().unwrap();
        findings
            .iter()
            .filter(|finding| finding["kind"] == "network-beyond-allowlist")
            .cloned()
            .collect()
    };
    assert_eq!(
        flagged("scraper"),
        [json!({
            "kind": "network-beyond-allowlist",
            "message": "Its network reaches beyond the team's allowlist: `*.example.com`, `*.sentry.io` (from shared/telemetry.md)."
        })]
    );
    assert!(flagged("triage").is_empty() && flagged("legacy").is_empty());

    // Everything else is the built-in's, as it draws it, but for the owner and the finding.
    let drawn = by_id(&built_in, "entities");
    assert_eq!(entities.len(), drawn.len());
    for (id, entity) in drawn {
        let mut expected = entity.clone();
        if let Some(owner) = entities[&id]["data"].get("owner") {
            expected["data"]["owner"] = owner.clone();
        }
        let added = flagged(entity["label"].as_str().unwrap());
        expected["data"]["findings"].as_array_mut().unwrap().extend(added);
        assert_eq!(entities.get(&id), Some(&expected), "{id}");
    }
    assert_eq!(extended["relationships"], built_in["relationships"]);
    assert_eq!(extended["metadata"], built_in["metadata"]);
}

#[test]
fn a_composition_naming_a_missing_pass_fails_naming_its_passes() {
    let error = collect(defaults().after("permissions", [owners()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `permissions`") && error.contains("files, workflows, locks, capabilities, groups, graph"),
        "{error}"
    );
}
