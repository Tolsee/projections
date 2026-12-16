//! The `code-statistics` built-in: [`projections_extractor_code_counts`]'s default composition of passes, which a team
//! composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_code_counts::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "code-statistics";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Code statistics",
        description: "Counted files, code, comment and blank lines by language, split into test and other files",
        schema: "metrics/v0",
        renderer: "code-statistics",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({"include":"Array of globs to count; default every file","exclude":"Array of globs to skip in addition to the defaults","defaultExcludes":"Set false to count dependency, output and lockfile paths too","languages":"Map of file extension to a tokei language name","tests":"Array of globs classifying test files; default common test conventions; [] classifies none"}),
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

    // Every file counts, unless it names those it counts.
    globs(inputs, &["include"])
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
