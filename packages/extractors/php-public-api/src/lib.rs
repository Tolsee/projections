//! A PHP package's public API, read statically: the default composition of the [`projections_extractor_php_api`]
//! library's passes. No PHP is needed and no code of the examined repository runs, so it needs no `--trust`.

use anyhow::Result;
use projections_extractor_php_api::constants::{COMPOSER_JSON, SCHEMA};
use projections_extractor_php_api::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub use projections_extractor_php_api::composer;

pub const ID: &str = "php-public-api";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "PHP public API",
        description: "A Composer package's public namespaces, classes, interfaces, traits, enums, functions and constants, parsed without running PHP",
        schema: SCHEMA,
        renderer: "api",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({
            "root": "The package's directory, holding composer.json, relative to the repository; default the root",
            "namespaces": "Namespaces to read (`Acme\\\\Ledger`), each with the namespaces inside it; default every namespace the package autoloads"
        }),
        template_inputs: None,
        template_execution: None,
        detects: &["composer.json", "**/composer.json"],
    }
}

/// Parsing runs nothing of the repository's, so it needs no trust.
pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;
    under_input(inputs, "root", &[COMPOSER_JSON, "**/*.php"])
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
