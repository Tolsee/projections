//! The `command-output` built-in: [`projections_extractor_command_results`]'s default composition of passes, which a
//! team composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_command_results::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "command-output";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Command output",
        description: "Captured stdout from named CLI commands",
        schema: "graph/v0",
        renderer: "text-diff",
        trust: Trust::WhenExecutingTools,
        access: projections_extractor_sdk::Access::Checkout,
        determinism: projections_extractor_sdk::Determinism::Environmental,
        inputs: json!({"commands":"Array of {id, label, command} with stable ID and executable argv; each command runs in both revisions (requires --trust)"}),
        template_inputs: None,
        template_execution: None,
        detects: &[],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    true
}

/// The files whose changes may change what it shows: any, since its commands may read anything.
pub fn relevance(_inputs: &Value) -> Vec<String> {
    Vec::new()
}

/// The programs this extractor runs with `inputs`, which `projections doctor` and `explore` check are installed: each
/// command's own.
pub fn programs(inputs: &Value) -> Vec<projections_extractor_sdk::Program> {
    inputs["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| command["command"].get(0).and_then(Value::as_str))
        .map(|program| projections_extractor_sdk::Program::fixed(program, "install it, as the project's own tooling does"))
        .collect()
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
