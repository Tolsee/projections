//! The `go-dependencies` built-in: [`projections_extractor_go_modules`]'s default composition of passes, which a team
//! composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_go_modules::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "go-dependencies";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Go dependencies",
        description: "The modules a go.mod requires, direct or indirect, with their versions, replacements and exclusions",
        schema: "graph/v0",
        renderer: "dependencies",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({"module": "Repository-relative directory of the go.mod; default \".\""}),
        template_inputs: None,
        template_execution: None,
        detects: &["go.mod", "**/go.mod"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    under_input(inputs, "module", &["go.mod"])
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
