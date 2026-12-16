//! The `repository-map` built-in: [`projections_extractor_repository_layout`]'s default composition of passes, which a
//! team composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_repository_layout::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "repository-map";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Repository map",
        description: "Tracked and untracked nonignored file hierarchy",
        schema: "graph/v0",
        renderer: "file-packing",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({"include":"Array of globs to map; default every file","exclude":"Array of globs to skip","lines":"Boolean; also count the lines of each text file (default false)"}),
        template_inputs: None,
        template_execution: None,
        detects: &[],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    // Every file is on the map, unless it names those it maps.
    globs(inputs, &["include"])
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
