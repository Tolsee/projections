//! The library composed as a team's extension would compose it: the default passes plus a convention of its own. A
//! monorepo records each package's architectural layer in its `composer.json` under `extra.acme.layer`, and a package
//! may only require packages of its own layer or a lower one. A pass after `graph` draws each project's layer and marks
//! the requirements that reach up a layer, while every package, every other relationship and the metadata stay as the
//! built-in draws them.

use projections_extractor_composer::{Database, PASS_GRAPH, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{Context, repository_files, testing};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The layers, lowest first.
const LAYERS: [&str; 3] = ["domain", "application", "infrastructure"];

/// The layer a project's manifest records, as its index in [`LAYERS`].
fn layer(database: &Database, id: &str) -> Option<usize> {
    let layer = database.project(id)?.json["extra"]["acme"]["layer"].as_str()?;
    LAYERS.iter().position(|known| *known == layer)
}

/// The team's convention: each project's layer, and a requirement that reaches up a layer marked as a violation.
fn layering() -> Pass {
    Pass::new("acme-layering", |database: &mut Database| {
        let layers: BTreeMap<String, usize> = database
            .project_ids
            .keys()
            .filter_map(|id| Some((id.clone(), layer(database, id)?)))
            .collect();
        for entity in &mut database.entities {
            if let Some(layer) = entity["id"].as_str().and_then(|id| layers.get(id)) {
                entity["data"]["layer"] = json!(LAYERS[*layer]);
            }
        }
        for relationship in &mut database.relationships {
            let ends = (relationship["from"].as_str(), relationship["to"].as_str());
            let (Some(from), Some(to)) = (ends.0.and_then(|id| layers.get(id)), ends.1.and_then(|id| layers.get(id))) else {
                continue;
            };
            if to > from {
                relationship["data"]["violation"] = json!(format!("{} requires {}", LAYERS[*from], LAYERS[*to]));
            }
        }
        Ok(())
    })
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A monorepo whose root installs its three packages from a path repository; `orders`, in the domain, requires
/// `mailer`, in the infrastructure.
fn monorepo(root: &Path) {
    write(
        root,
        "composer.json",
        r#"{"name": "acme/shop", "repositories": [{"type": "path", "url": "packages/*"}], "require": {"acme/orders": "@dev", "acme/checkout": "@dev", "psr/log": "^3.0"}}"#,
    );
    write(
        root,
        "packages/orders/composer.json",
        r#"{"name": "acme/orders", "extra": {"acme": {"layer": "domain"}}, "require": {"acme/mailer": "@dev"}}"#,
    );
    write(
        root,
        "packages/checkout/composer.json",
        r#"{"name": "acme/checkout", "extra": {"acme": {"layer": "application"}}, "require": {"acme/orders": "@dev", "psr/log": "^3.0"}}"#,
    );
    write(
        root,
        "packages/mailer/composer.json",
        r#"{"name": "acme/mailer", "extra": {"acme": {"layer": "infrastructure"}}}"#,
    );
    let lockfile = json!({"packages": [
        {"name": "acme/checkout", "version": "dev-main", "dist": {"type": "path", "url": "packages/checkout"}, "require": {"acme/orders": "@dev", "psr/log": "^3.0"}},
        {"name": "acme/mailer", "version": "dev-main", "dist": {"type": "path", "url": "packages/mailer"}},
        {"name": "acme/orders", "version": "dev-main", "dist": {"type": "path", "url": "packages/orders"}, "require": {"acme/mailer": "@dev"}},
        {"name": "psr/log", "version": "3.0.2", "source": {"type": "git", "url": "https://github.com/php-fig/log.git", "reference": "f16e1d5"}}
    ], "packages-dev": []});
    write(root, "composer.lock", &lockfile.to_string());
}

fn context(root: &Path) -> Context {
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "composer", "extractor": {"command": ["acme-composer"]}, "inputs": {}});
    testing::context(root, definition).with_files(files)
}

fn run(root: &Path, passes: Passes) -> anyhow::Result<Value> {
    testing::extract(&context(root), |cx| extract(cx, passes))
}

fn find<'a>(extraction: &'a Value, key: &str, id: &str) -> &'a Value {
    extraction[key]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("no {key} {id}"))
}

#[test]
fn a_pass_after_graph_draws_layers_and_marks_a_requirement_that_reaches_up() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    monorepo(root);

    let builtin = run(root, defaults()).unwrap();
    let extended = run(root, defaults().after(PASS_GRAPH, [layering()])).unwrap();

    let orders = find(&extended, "entities", "project:packages%2Forders");
    assert_eq!(orders["data"]["layer"], "domain");
    assert!(
        find(&builtin, "entities", "project:packages%2Forders")["data"]
            .get("layer")
            .is_none()
    );
    let upward = "depends-on:project%3Apackages%252Forders:project%3Apackages%252Fmailer";
    assert_eq!(
        find(&extended, "relationships", upward)["data"]["violation"],
        "domain requires infrastructure"
    );
    // checkout, in the application layer, may require orders, in the domain.
    let downward = "depends-on:project%3Apackages%252Fcheckout:project%3Apackages%252Forders";
    assert_eq!(
        find(&extended, "relationships", downward)["data"],
        find(&builtin, "relationships", downward)["data"]
    );

    // Everything else is the built-in's: the root, the locked package, every other relationship and the metadata.
    for id in ["project:.", "package:psr%2Flog"] {
        assert_eq!(find(&extended, "entities", id), find(&builtin, "entities", id), "{id}");
    }
    let (built, extended_relationships) = (
        builtin["relationships"].as_array().unwrap(),
        extended["relationships"].as_array().unwrap(),
    );
    assert_eq!(built.len(), extended_relationships.len());
    for (before, after) in built
        .iter()
        .zip(extended_relationships)
        .filter(|(before, _)| before["id"] != upward)
    {
        assert_eq!(before, after);
    }
    assert_eq!(extended["metadata"], builtin["metadata"]);
}

#[test]
fn a_pass_before_graph_may_remove_locked_packages() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    monorepo(root);
    // Leave the first locked package out: every index after it moves.
    let unlock = Pass::new("unlock-checkout", |database: &mut Database| {
        database.locks[0].lockfile.packages.remove(0);
        Ok(())
    });
    let extraction = run(root, defaults().before(PASS_GRAPH, [unlock])).unwrap();
    assert_eq!(find(&extraction, "entities", "package:psr%2Flog")["data"]["version"], "3.0.2");
    assert!(
        find(&extraction, "entities", "project:packages%2Forders")["data"]
            .get("layer")
            .is_none()
    );
}

#[test]
fn a_composition_naming_a_missing_pass_fails() {
    let directory = tempfile::tempdir().unwrap();
    monorepo(directory.path());
    let error = run(directory.path(), defaults().after("resolve", [layering()])).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("`resolve`"), "{message}");
    assert!(message.contains("projects, lockfiles, graph"), "{message}");
}
