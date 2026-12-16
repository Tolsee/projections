//! Node workspace package graph with declared ranges and lockfile resolutions, read the way npm, pnpm, Yarn and Bun
//! read them: the default composition of the [`projections_extractor_node_workspace`] library's passes.

use anyhow::Result;
use projections_extractor_node_workspace::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub use projections_extractor_node_workspace::{Manager, unsupported_lockfile};

pub const ID: &str = "workspace-dependencies";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Workspace dependencies",
        description: "Node workspace packages, declared dependency ranges and lockfile resolutions for npm, pnpm, Yarn and Bun",
        schema: "graph/v0",
        renderer: "dependencies",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({"root":"Repository-relative workspace root; default \".\"","packageManager":"npm, pnpm, yarn or bun; default from package.json packageManager or the lockfile present"}),
        template_inputs: None,
        template_execution: None,
        detects: &["package.json"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    under_input(
        inputs,
        "root",
        &[
            "**/package.json",
            "package-lock.json",
            "npm-shrinkwrap.json",
            "pnpm-lock.yaml",
            "pnpm-workspace.yaml",
            "yarn.lock",
            ".yarnrc.yml",
            "bun.lock",
            "bun.lockb",
            ".npmrc",
            "bunfig.toml",
        ],
    )
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
