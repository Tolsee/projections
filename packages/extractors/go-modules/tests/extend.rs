//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's conventions composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its passes are the
//! example the README's "Extending" section shows.

use projections_extractor_go_modules::{PASS_REQUIREMENTS, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{key, repository_files, testing};
use serde_json::{Map, Value, json};
use std::fs;

const GO_MOD: &str = "module github.com/acme/billing

go 1.24

require (
\tgithub.com/acme/money v1.4.0
\tgithub.com/acme/money/v2 v2.0.1
\tgithub.com/spf13/cobra v1.9.1
\tgithub.com/acme/ledger v0.0.0-00010101000000-000000000000
\tgolang.org/x/sync v0.14.0 // indirect
)

replace github.com/acme/ledger => ../ledger
";

/// The team's own modules (`github.com/acme/...`, of any major version) are marked internal.
fn ours() -> Pass {
    Pass::new("ours", |modules| {
        for requirement in &mut modules.requirements {
            if requirement.require.path.starts_with("github.com/acme/") {
                requirement.data.insert("internal".into(), true.into());
            }
        }
        Ok(())
    })
}

/// A sibling module of the repository, required through a directory replacement, is drawn by its own projection.
fn without_siblings() -> Pass {
    Pass::new("without-siblings", |modules| {
        modules
            .requirements
            .retain(|requirement| requirement.replace.as_ref().is_none_or(|replace| replace.new_version.is_some()));
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_REQUIREMENTS, [ours(), without_siblings()])
}

/// The extraction `passes` make of a module whose go.mod is `GO_MOD`.
fn collect(passes: Passes) -> anyhow::Result<Value> {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("go.mod"), GO_MOD).unwrap();
    let definition = json!({"id": "go", "extractor": "go-dependencies", "inputs": {}});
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
    let (entities, relationships) = (by_id(&extended, "entities"), by_id(&extended, "relationships"));

    // The team's modules, of either major version, are marked; a third-party one isn't.
    let package = |module: &str| key(&["package", module]);
    for module in ["github.com/acme/money", "github.com/acme/money/v2"] {
        assert_eq!(entities[&package(module)]["data"]["internal"], true, "{module}");
    }
    assert_eq!(entities[&package("github.com/spf13/cobra")]["data"].get("internal"), None);
    // The sibling module, and its requirement, are left out.
    let sibling = package("github.com/acme/ledger");
    assert!(by_id(&built_in, "entities").contains_key(&sibling));
    assert!(!entities.contains_key(&sibling), "{:?}", entities.keys());
    assert!(relationships.values().all(|relationship| relationship["to"] != sibling.as_str()));

    // Everything else is the built-in's, as it draws it, but for the mark.
    for (id, entity) in by_id(&built_in, "entities").into_iter().filter(|(id, _)| *id != sibling) {
        let mut expected = entity.clone();
        let ours = entity["label"].as_str().is_some_and(|label| label.starts_with("github.com/acme/"));
        if entity["kind"] == "package" && ours {
            expected["data"]["internal"] = json!(true);
        }
        assert_eq!(entities.get(&id), Some(&expected), "{id}");
    }
    for (id, relationship) in by_id(&built_in, "relationships")
        .into_iter()
        .filter(|(_, r)| r["to"] != sibling.as_str())
    {
        assert_eq!(relationships.get(&id), Some(&relationship), "{id}");
    }
    assert_eq!(extended["metadata"], built_in["metadata"]);
}

#[test]
fn a_composition_naming_a_missing_pass_fails_naming_its_passes() {
    let error = collect(defaults().after("lockfile", [ours()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `lockfile`") && error.contains("manifest, requirements, graph"),
        "{error}"
    );
}
