//! The `github-agentic-workflows` built-in: [`projections_extractor_agentic_workflows`]'s default composition of
//! passes, which a team composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_agentic_workflows::{SCHEMA, defaults, extract};
use projections_extractor_sdk::{Access, Context, Descriptor, Determinism, Trust};
use serde_json::{Value, json};

pub const ID: &str = "github-agentic-workflows";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Agentic workflows",
        description: "GitHub Agentic Workflows: what starts each one, its engine, tools and their scope, network, permissions, safe outputs, budgets and imports, and whether its lock file is current",
        schema: SCHEMA,
        renderer: "agentic-workflows",
        trust: Trust::None,
        access: Access::Files,
        determinism: Determinism::Pure,
        inputs: json!({
            "paths": "Array of globs selecting workflow markdown; default .github/workflows/*.md. Files without `on` (shared components) and README.md are skipped",
            "exclude": "Array of globs to skip",
            "groups": "\"prefix\" to group each workflow with the workflows named after it and a dash, or an object of group name to globs of workflow paths or names",
            "classes": "An object of class name (such as guardrail) to globs of import paths and skill references; the comparator warns when a classified import or skill is removed",
        }),
        template_inputs: None,
        template_execution: None,
        detects: &[".github/workflows/*.md"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    let mut paths = globs(inputs, &["paths"]);
    if paths.is_empty() {
        paths = under(".", &[".github/workflows/**/*.md"]);
    }
    // Each workflow's compiled lock file beside it, which it reads too.
    let locks: Vec<String> = paths
        .iter()
        .filter_map(|path| path.strip_suffix(".md"))
        .map(|path| format!("{path}.lock.yml"))
        .collect();
    paths.extend(locks);
    paths
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
