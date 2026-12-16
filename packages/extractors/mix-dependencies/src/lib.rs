//! The packages a Mix project locks: `mix.lock` with the dependencies each
//! `mix.exs` declares (an umbrella's applications too), read from the
//! revision's files with no Elixir, no Mix and no network.
//!
//! The built-in is composable (see docs/design/decomposable-built-ins.md): everything it extracts is the public
//! `projections-extractor-mix` library, and its extraction is that library's default composition,
//! `extract(cx, defaults())`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_mix::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "mix-dependencies";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Mix dependencies",
        description: "The Hex and Git packages a mix.lock locks, what each depends on and which each mix.exs declares",
        schema: "graph/v0",
        renderer: "dependencies",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({"root": "Repository-relative project or umbrella directory holding mix.exs and mix.lock; default \".\""}),
        template_inputs: None,
        template_execution: None,
        detects: &["mix.lock", "**/mix.lock"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    under_input(inputs, "root", &["**/mix.exs", "mix.lock"])
}

/// The default composition of the `mix` library's passes.
pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
