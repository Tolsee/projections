//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's convention composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its pass is the
//! example the README's "Extending" section shows.

use projections_extractor_php_api::{Declared, PASS_PARSE, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;

const FILES: [(&str, &str); 3] = [
    (
        "composer.json",
        r#"{"name": "acme/queue", "autoload": {"psr-4": {"Acme\\Queue\\": "src/"}}}"#,
    ),
    (
        "src/Client.php",
        "<?php
namespace Acme\\Queue;

use Acme\\Queue\\Attributes\\Experimental;

final class Client
{
    public function __construct(public string $queue, #[Experimental] public readonly int $retries = 3) {}

    public function send(string $message): void {}

    #[Experimental]
    public function sendBatch(array $messages): void {}
}

#[Experimental]
final class PriorityClient
{
    public function send(string $message, int $priority): void {}
}
",
    ),
    (
        "src/Attributes/Experimental.php",
        "<?php
namespace Acme\\Queue\\Attributes;

#[\\Attribute]
final class Experimental {}
",
    ),
];

/// Whether a declaration carries the team's `#[Experimental]` attribute, however it's written.
fn experimental(declared: &Declared) -> bool {
    declared.attributes.iter().any(|attribute| {
        attribute
            .trim_start_matches("#[")
            .trim_start_matches('\\')
            .starts_with("Experimental")
    })
}

/// The team's convention: API marked experimental isn't part of its compatibility promise, so it stays out of review.
fn stable_only() -> Pass {
    Pass::new("stable-only", |api| {
        api.retain(|declared| !experimental(declared));
        Ok(())
    })
}

/// The convention on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_PARSE, [stable_only()])
}

fn collect(passes: Passes) -> anyhow::Result<Value> {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in FILES {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let root = root.path().canonicalize().unwrap();
    let definition = json!({"id": "api", "extractor": "php-public-api", "inputs": {}});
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
    let hidden: Vec<String> = [
        "php:Acme\\Queue\\Client::sendBatch()",
        // A promoted property is a declaration of its own; the constructor keeps its parameter.
        "php:Acme\\Queue\\Client::$retries",
        "php:Acme\\Queue\\PriorityClient",
        "php:Acme\\Queue\\PriorityClient::send()",
    ]
    .map(str::to_owned)
    .to_vec();
    for id in &hidden {
        assert!(
            ids(&built_in).contains(&id.as_str()),
            "the built-in shows {id}: {:?}",
            ids(&built_in)
        );
    }

    let extended = collect(compose()).unwrap();
    for id in &hidden {
        assert!(!ids(&extended).contains(&id.as_str()), "{id} is hidden: {:?}", ids(&extended));
    }
    for relationship in extended["relationships"].as_array().unwrap() {
        for end in ["from", "to"] {
            let id = relationship[end].as_str().unwrap();
            assert!(ids(&extended).contains(&id), "{relationship} ends at a declaration it shows");
        }
    }
    // Everything else is the built-in's, as it draws it.
    let shown: Vec<&Value> = built_in["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entity| !hidden.iter().any(|id| entity["id"] == id.as_str()))
        .collect();
    let kept: Vec<&Value> = extended["entities"].as_array().unwrap().iter().collect();
    assert_eq!(kept, shown);
    assert_eq!(extended["metadata"], built_in["metadata"]);
}

#[test]
fn a_composition_naming_a_missing_pass_fails_naming_its_passes() {
    let error = collect(defaults().after("lex", [stable_only()])).unwrap_err();
    assert!(
        format!("{error:#}").contains("a pass after `lex`, which it doesn't have; its passes are manifest, parse, declarations"),
        "{error:#}"
    );
}

/// A doc comment keeps every tag's name, so a team's own tags (`@experimental`) are a convention's to read.
#[test]
fn a_doc_comment_keeps_every_tags_name() {
    let doc = projections_extractor_php_api::Doc::read(Some("/**\n * Sends a batch.\n * @experimental\n * @deprecated Use send().\n */"));
    assert_eq!(doc.tags, ["experimental", "deprecated"]);
    assert_eq!(doc.deprecated.as_deref(), Some("Use send()."));
}
