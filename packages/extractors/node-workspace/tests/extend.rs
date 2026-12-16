//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's convention composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its pass is the
//! example the README's "Extending" section shows.

use projections_extractor_node_workspace::{PASS_GRAPH, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;

const FILES: [(&str, &str); 4] = [
    ("package.json", r#"{"name": "shop", "private": true, "workspaces": ["packages/*"]}"#),
    (
        "packages/orders/package.json",
        r#"{"name": "@shop/orders", "version": "1.0.0", "shop": {"layer": "domain"}, "dependencies": {"@shop/money": "*"}}"#,
    ),
    (
        "packages/money/package.json",
        r#"{"name": "@shop/money", "version": "1.0.0", "shop": {"layer": "kernel"}}"#,
    ),
    (
        "packages/web/package.json",
        r#"{"name": "@shop/web", "version": "1.0.0", "dependencies": {"@shop/orders": "*"}}"#,
    ),
];

/// The team records each package's architectural layer in its manifest, under `shop.layer`: the convention draws it.
fn layers() -> Pass {
    Pass::new("layers", |dependencies| {
        let mut layers = Vec::new();
        for entity in &dependencies.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            if let Some(layer) = dependencies
                .package(id)
                .and_then(|package| package.manifest["shop"]["layer"].as_str())
            {
                layers.push((id.to_owned(), layer.to_owned()));
            }
        }
        for (id, layer) in layers {
            if let Some(entity) = dependencies.entities.iter_mut().find(|entity| entity["id"] == id.as_str()) {
                entity["data"]["layer"] = json!(layer);
            }
        }
        Ok(())
    })
}

/// The convention on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_GRAPH, [layers()])
}

fn collect(passes: Passes) -> anyhow::Result<Value> {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in FILES {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let root = root.path().canonicalize().unwrap();
    let definition = json!({"id": "dependencies", "extractor": "workspace-dependencies", "inputs": {}});
    let cx = testing::context(&root, definition).with_files(repository_files(&root).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes))
}

fn entity<'a>(extraction: &'a Value, label: &str) -> &'a Value {
    let entities = extraction["entities"].as_array().unwrap();
    entities
        .iter()
        .find(|entity| entity["label"] == label)
        .unwrap_or_else(|| panic!("no {label} in {entities:?}"))
}

#[test]
fn a_teams_convention_composes_on_the_built_in() {
    let built_in = collect(defaults()).unwrap();
    let extended = collect(compose()).unwrap();
    for (label, layer) in [("@shop/orders", "domain"), ("@shop/money", "kernel")] {
        assert!(entity(&built_in, label)["data"].get("layer").is_none());
        let mut drawn = entity(&extended, label).clone();
        assert_eq!(drawn["data"]["layer"], layer);
        // Everything else the built-in draws of the package is kept.
        drawn["data"].as_object_mut().unwrap().remove("layer");
        assert_eq!(&drawn, entity(&built_in, label));
    }
    // A package without the field, and the root, are the built-in's, and so is the graph between them.
    for label in ["@shop/web", "shop"] {
        assert_eq!(entity(&extended, label), entity(&built_in, label));
    }
    assert_eq!(extended["relationships"], built_in["relationships"]);
    assert_eq!(extended["metadata"], built_in["metadata"]);
}

#[test]
fn a_composition_naming_a_missing_pass_fails_naming_its_passes() {
    let error = collect(defaults().before("resolve", [layers()])).unwrap_err();
    assert!(
        format!("{error:#}").contains("a pass before `resolve`, which it doesn't have; its passes are workspace, lockfile, graph"),
        "{error:#}"
    );
}
