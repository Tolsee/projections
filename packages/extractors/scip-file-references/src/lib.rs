//! Cross-file definition references from a SCIP index, produced at each revision by the project's own SCIP indexer or
//! read from an existing index file.
//!
//! The built-in is composable (see docs/design/decomposable-built-ins.md): everything it extracts is the public
//! `projections-extractor-scip` library, and its extraction is that library's default composition,
//! `extract(cx, defaults())`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_scip::{OUTPUT, defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub use projections_extractor_scip::document_root;

pub const ID: &str = "scip-file-references";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "SCIP file references",
        description: "Cross-file definition references from a SCIP index produced by the project's own indexer",
        schema: "graph/v0",
        renderer: "graph",
        trust: Trust::WhenExecutingTools,
        access: projections_extractor_sdk::Access::Checkout,
        determinism: projections_extractor_sdk::Determinism::Environmental,
        inputs: json!({
            "indexer":"SCIP indexer argv run at each revision, such as [\"scip-typescript\",\"index\",\"--output\",\"{output}\"]; {output} names a private index path, otherwise the indexer writes index.scip in its working directory. Requires --trust",
            "index":"Repository-relative SCIP index to read instead of running an indexer; it must match the revision",
            "root":"Repository-relative directory the indexer runs in and the index's document paths are relative to; default \".\""
        }),
        template_inputs: Some(json!({"indexer":["scip-typescript","index","--output",OUTPUT]})),
        template_execution: None,
        detects: &["*.scip", "**/*.scip"],
    }
}

/// Running an indexer executes the project's tooling; reading an index does not.
pub fn requires_trust(inputs: &Value) -> bool {
    inputs.get("index").is_none_or(Value::is_null)
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    // A committed index, else the directory its indexer runs in (the whole project by default).
    let index = named(inputs, &["index"]);
    if index.is_empty() { named(inputs, &["root"]) } else { index }
}

/// The programs this extractor runs with `inputs`, which `projections doctor` and `explore` check are installed.
pub fn programs(inputs: &Value) -> Vec<projections_extractor_sdk::Program> {
    if !requires_trust(inputs) {
        return Vec::new();
    }
    inputs["indexer"]
        .get(0)
        .and_then(Value::as_str)
        .map(|indexer| {
            projections_extractor_sdk::Program::fixed(
                indexer,
                "install the SCIP indexer inputs.indexer names, as the project's own tooling does",
            )
            .from(inputs["root"].as_str())
        })
        .into_iter()
        .collect()
}

/// The default composition of the `scip` library's passes.
pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
