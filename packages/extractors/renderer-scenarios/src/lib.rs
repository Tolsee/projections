//! The `renderer-scenarios` built-in: [`projections_extractor_scenario_catalog`]'s default composition of passes, which
//! a team composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_scenario_catalog::{DEFAULT_INCLUDE, defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "renderer-scenarios";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Renderer scenarios",
        description: "Renderer fixture scenarios (projections.scenarios documents) with their synthetic extractions and comparisons",
        schema: "graph/v0",
        renderer: "gallery",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({
            "include": "Globs of projections.scenarios documents to read; default **/scenarios.json",
            "exclude": "Globs of documents to leave out"
        }),
        template_inputs: None,
        template_execution: None,
        detects: &[DEFAULT_INCLUDE],
    }
}

/// It reads files and compares them in the comparator sandbox: never trust.
pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    let include = globs(inputs, &["include"]);
    if include.is_empty() {
        under(".", &[DEFAULT_INCLUDE])
    } else {
        include
    }
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
