//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's conventions composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its passes are the
//! examples the README's "Extending" section shows.

use projections_extractor_arm::{PASS_REFERENCES, PASS_RESOURCES, Pass, Passes, SENSITIVE, defaults, extract, lookup};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const VM: &str =
    "/subscriptions/4f6c2b1e-9a3d-4c57-8e21-6b0d9f3a7c45/resourcegroups/rg-shop-prod/providers/microsoft.compute/virtualmachines/vm-api";
const VAULT: &str =
    "/subscriptions/4f6c2b1e-9a3d-4c57-8e21-6b0d9f3a7c45/resourcegroups/rg-shop-prod/providers/microsoft.keyvault/vaults/kv-shop-prod";

/// The team's secret naming: a property whose name has `pepper` in it holds the pepper its passwords are hashed with.
fn peppers() -> Pass {
    Pass::new("peppers", |database| {
        database.secrets.words.push("pepper".into());
        Ok(())
    })
}

/// The team's convention: a resource's `keyVault` tag names the vault it reads its secrets from, which its properties
/// never mention.
fn vaults() -> Pass {
    Pass::new("vaults", |database| {
        for (key, resource) in &database.resources {
            let Some(name) = resource.payload["tags"]["keyVault"].as_str() else {
                continue;
            };
            if let Some(vault) = lookup(&database.resources, "Microsoft.KeyVault/vaults", name) {
                let reference = database.references.entry((key.clone(), vault)).or_default();
                reference.attributes.insert("tags.keyVault".into());
            }
        }
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults().before(PASS_RESOURCES, [peppers()]).after(PASS_REFERENCES, [vaults()])
}

/// The head fixture's what-if result, with the VM tagged with its vault and a pepper.
fn what_if() -> Value {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../azure-what-if/tests/fixtures/head/what-if.json");
    let mut result: Value = serde_json::from_str(&fs::read_to_string(fixture).unwrap()).unwrap();
    for change in result["changes"].as_array_mut().unwrap() {
        if change["resourceId"].as_str().unwrap().to_lowercase() == VM {
            change["after"]["tags"] = json!({"keyVault": "kv-shop-prod", "hashPepper": "salt-and-pepper"});
        }
    }
    result
}

/// The extraction `passes` make of the result, with the head fixture's compiled template.
fn extraction(passes: Passes) -> Value {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("what-if.json"), what_if().to_string()).unwrap();
    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join("../azure-what-if/tests/fixtures/head/main.json");
    fs::copy(template, root.path().join("main.json")).unwrap();
    let definition = json!({"id": "azure", "extractor": "azure-what-if",
        "inputs": {"whatIfJsonPath": "what-if.json", "templateJsonPath": "main.json"}});
    let cx = testing::context(root.path(), definition).with_files(repository_files(root.path()).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes)).unwrap()
}

fn entity<'a>(extraction: &'a Value, id: &str) -> &'a Value {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap()
}

fn reference<'a>(extraction: &'a Value, from: &str, to: &str) -> Option<&'a Value> {
    extraction["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["kind"] == "references" && edge["from"] == from && edge["to"] == to)
}

#[test]
fn a_teams_secret_naming_and_vault_tags_compose_on_the_default() {
    let built_in = extraction(defaults());
    let extended = extraction(compose());

    // The built-in can't know the team's names: it shows the pepper and draws no reference from the tag.
    assert_eq!(entity(&built_in, VM)["data"]["values"]["tags"]["hashPepper"], "salt-and-pepper");
    assert!(reference(&built_in, VM, VAULT).is_none());

    assert_eq!(entity(&extended, VM)["data"]["values"]["tags"]["hashPepper"], SENSITIVE);
    assert_eq!(entity(&extended, VM)["data"]["values"]["tags"]["keyVault"], "kv-shop-prod");
    assert_eq!(
        reference(&extended, VM, VAULT).unwrap()["data"],
        json!({"attributes": ["tags.keyVault"]})
    );

    // Everything else is as the built-in draws it: the same entities, relationships and metadata.
    let mut restored = extended.clone();
    restored["relationships"]
        .as_array_mut()
        .unwrap()
        .retain(|edge| !(edge["kind"] == "references" && edge["from"] == VM && edge["to"] == VAULT));
    for entity in restored["entities"].as_array_mut().unwrap() {
        if entity["id"] == VM {
            entity["data"]["values"]["tags"]["hashPepper"] = json!("salt-and-pepper");
        }
    }
    assert_eq!(restored, built_in);
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let root = tempfile::tempdir().unwrap();
    let definition = json!({"id": "azure", "extractor": "azure-what-if", "inputs": {"whatIfJsonPath": "what-if.json"}});
    let cx = testing::context(root.path(), definition).with_files(vec![]);
    let error = extract(&cx, defaults().after("graph", [vaults()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `graph`") && error.contains("what-if, resources, containment, references, dependencies"),
        "{error}"
    );
}
