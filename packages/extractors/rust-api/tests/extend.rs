//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's convention composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its pass is the
//! example the README's "Extending" section shows.
//!
//! The crate is `tests/fixtures/conventions`, read from the rustdoc JSON nightly-2026-09-17 wrote for it
//! (`tests/fixtures/conventions.json`), so the test needs no toolchain.

use projections_extractor_rust_api::{Api, PASS_DECLARATIONS, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::path::Path;

/// Whether the item an entity is drawn from is marked unstable: its documentation starts with `**Unstable:**`.
fn unstable(api: &Api, entity: &Value) -> bool {
    let docs = entity["id"]
        .as_str()
        .and_then(|id| api.item(id))
        .and_then(|item| item["docs"].as_str());
    docs.is_some_and(|docs| docs.starts_with("**Unstable:**"))
}

/// The team's convention: API it marks unstable isn't part of its compatibility promise, so it stays out of review.
fn stable_only() -> Pass {
    Pass::new("stable-only", |api| {
        api.retain(|api, entity| !unstable(api, entity));
        Ok(())
    })
}

/// The convention on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_DECLARATIONS, [stable_only()])
}

fn collect(passes: Passes) -> anyhow::Result<Value> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap();
    let definition = json!({"id": "api", "extractor": "rust-public-api", "inputs": {"rustdocJson": "conventions.json"}});
    let cx = testing::context(&root, definition).with_files(repository_files(&root).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes))
}

fn ids(extraction: &Value) -> Vec<&str> {
    let entities = extraction["entities"].as_array().unwrap();
    entities.iter().map(|entity| entity["id"].as_str().unwrap()).collect()
}

#[test]
fn a_teams_convention_composes_on_the_built_in() {
    let built_in = collect(defaults()).unwrap();
    let hidden = [
        "rust:queue_client::priorities",
        "rust:queue_client::priorities::Priority",
        "rust:queue_client::priorities::Priority::Low",
        "rust:queue_client::priorities::Priority::High",
        "rust:queue_client::priorities::DEFAULT",
        "rust:queue_client::Connection::send_batch",
    ];
    for id in hidden {
        assert!(ids(&built_in).contains(&id), "the built-in shows {id}: {:?}", ids(&built_in));
    }

    let extended = collect(compose()).unwrap();
    for id in hidden {
        assert!(!ids(&extended).contains(&id), "{id} is hidden: {:?}", ids(&extended));
    }
    for relationship in extended["relationships"].as_array().unwrap() {
        for end in ["from", "to"] {
            let id = relationship[end].as_str().unwrap();
            assert!(ids(&extended).contains(&id), "{relationship} ends at a declaration it shows");
        }
    }
    // Everything else is the built-in's, as it draws it, the deprecated type too: all but the unstable module and
    // method and what they contain (the enumeration's implementations too).
    let unstable = |id: &str| id.starts_with("rust:queue_client::priorities") || id == "rust:queue_client::Connection::send_batch";
    let shown: Vec<&Value> = built_in["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entity| !unstable(entity["id"].as_str().unwrap()))
        .collect();
    let kept: Vec<&Value> = extended["entities"].as_array().unwrap().iter().collect();
    assert_eq!(kept, shown);
    assert!(ids(&extended).contains(&"rust:queue_client::Connection::send"));
    assert!(ids(&extended).contains(&"rust:queue_client::LegacyConnection"));
    assert_eq!(extended["metadata"], built_in["metadata"]);
}

/// [`Api::item`] is the rustdoc item an entity is drawn from, with what the extraction doesn't carry.
#[test]
fn an_entitys_rustdoc_item_is_the_items_own() {
    let deprecation = Pass::new("deprecation", |api| {
        let item = api.item("rust:queue_client::LegacyConnection").expect("LegacyConnection's item");
        anyhow::ensure!(item["deprecation"]["note"] == "use `Connection`", "{item}");
        anyhow::ensure!(api.item("rust:queue_client::Missing").is_none(), "an unknown entity has no item");
        Ok(())
    });
    collect(defaults().after(PASS_DECLARATIONS, [deprecation])).unwrap();
}

#[test]
fn a_composition_naming_a_missing_pass_fails_naming_its_passes() {
    let error = collect(defaults().after("items", [stable_only()])).unwrap_err();
    assert!(
        format!("{error:#}").contains("a pass after `items`, which it doesn't have; its passes are rustdoc, declarations"),
        "{error:#}"
    );
}
