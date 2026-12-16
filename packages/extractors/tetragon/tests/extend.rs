//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's conventions composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its passes are the
//! examples the README's "Extending" section shows.

use projections_extractor_sdk::{repository_files, testing};
use projections_extractor_tetragon::{PASS_POLICIES, PASS_WORKLOADS, Pass, Passes, WorkloadKind, defaults, extract};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// The team's platform runs services as its own `Microservice` resources, whose pod template is `spec.pod`.
fn microservices() -> Pass {
    Pass::new("microservices", |database| {
        database.workload_kinds.push(WorkloadKind::new("Microservice", &["spec", "pod"]));
        Ok(())
    })
}

/// The team's convention: a policy's `security.example.com/owner` annotation names the team that owns it.
fn owners() -> Pass {
    Pass::new("owners", |database| {
        let model = &mut database.model;
        for entity in model.entities.iter_mut().filter(|entity| entity["kind"] == "policy") {
            let id = entity["id"].as_str().unwrap_or_default();
            let annotations = &model.resources[id]["metadata"]["annotations"];
            if let Some(owner) = annotations["security.example.com/owner"].as_str() {
                entity["data"]["owner"] = owner.into();
            }
        }
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults()
        .after(PASS_POLICIES, [owners()])
        .before(PASS_WORKLOADS, [microservices()])
}

const LEDGER: &str = "apiVersion: platform.example.com/v1
kind: Microservice
metadata:
  name: ledger
  namespace: payments
spec:
  pod:
    metadata:
      labels:
        app.kubernetes.io/part-of: payments
    spec:
      containers:
        - name: ledger
          image: ghcr.io/example/ledger:2.1.0
";

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to.join(entry.file_name())),
            false => {
                fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }
}

/// The extraction `passes` make of the deployment fixture's head, with the team's `Microservice` and an owner on
/// `protect-credentials`.
fn extraction(passes: Passes) -> Value {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tetragon-policies/tests/fixtures/deployment");
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    copy(&fixture.join("after"), &root);
    fs::write(root.join("deploy/apps/ledger.yaml"), LEDGER).unwrap();
    let policy = root.join("deploy/tetragon/protect-credentials.yaml");
    let text = fs::read_to_string(&policy).unwrap().replace(
        "  name: protect-credentials\n",
        "  name: protect-credentials\n  annotations:\n    security.example.com/owner: platform-security\n",
    );
    fs::write(&policy, text).unwrap();
    let inputs: Value = serde_json::from_str(&fs::read_to_string(fixture.join("inputs.json")).unwrap()).unwrap();
    let definition = json!({"id": "runtime-policies", "extractor": "tetragon-policies", "inputs": inputs});
    let cx = testing::context(&root, definition).with_files(repository_files(&root).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes)).unwrap()
}

fn entities<'a>(extraction: &'a Value, kind: &str, label: &str) -> Vec<&'a Value> {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entity| entity["kind"] == kind && entity["label"] == label)
        .collect()
}

#[test]
fn a_teams_workload_kind_and_owner_annotation_compose_on_the_default() {
    let built_in = extraction(defaults());
    let extended = extraction(compose());

    // The built-in doesn't know the team's resource or annotation.
    assert!(entities(&built_in, "workload", "ledger").is_empty());
    let policy = entities(&built_in, "policy", "protect-credentials")[0];
    assert!(policy["data"].get("owner").is_none());

    let ledger = entities(&extended, "workload", "ledger");
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0]["data"]["resource"], "Microservice");
    assert_eq!(ledger[0]["data"]["namespace"], "payments");
    let ledger_id = ledger[0]["id"].clone();
    let covering: Vec<&Value> = extended["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| edge["kind"] == "covers" && edge["to"] == ledger_id)
        .map(|edge| &edge["from"])
        .collect();
    // `protect-credentials` selects the payments pods, and `shell-guard` is namespaced in payments.
    assert_eq!(
        covering,
        [
            &json!("policy:tetragon:TracingPolicyNamespaced:payments:shell-guard"),
            &policy["id"]
        ]
    );
    assert_eq!(
        entities(&extended, "policy", "protect-credentials")[0]["data"]["owner"],
        "platform-security"
    );

    // Everything else is as the built-in draws it: the same entities, relationships and metadata.
    let mut restored = extended.clone();
    restored["entities"]
        .as_array_mut()
        .unwrap()
        .retain(|entity| entity["id"] != ledger_id);
    restored["relationships"]
        .as_array_mut()
        .unwrap()
        .retain(|edge| edge["to"] != ledger_id);
    for entity in restored["entities"].as_array_mut().unwrap() {
        if let Some(data) = entity["data"].as_object_mut() {
            data.remove("owner");
        }
    }
    assert_eq!(restored, built_in);
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let scratch = tempfile::tempdir().unwrap();
    let definition = json!({"id": "runtime-policies", "extractor": "tetragon-policies", "inputs": {}});
    let cx = testing::context(scratch.path(), definition).with_files(vec![]);
    let error = extract(&cx, defaults().before("rules", [owners()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass before `rules`") && error.contains("sources, crds, policies, agent, kernels, workloads"),
        "{error}"
    );
}
