//! The `xcode-modules` built-in: [`projections_extractor_xcode_project`]'s default composition of passes, which a team
//! composes its own conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_sdk::{Context, Descriptor, Trust};
use projections_extractor_xcode_project::{defaults, extract};
use serde_json::{Value, json};

pub const ID: &str = "xcode-modules";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Xcode modules",
        description: "Xcode targets with their module names, target and package product dependencies, and the modules their Swift sources import",
        schema: "graph/v0",
        renderer: "dependencies",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({
            "projects": "Array of .xcodeproj paths; default every one in the repository",
            "configuration": "Build configuration whose settings name modules; default each target's default configuration",
            "imports": "Read the modules each target's Swift files import; default true"
        }),
        template_inputs: None,
        template_execution: None,
        detects: &["**/*.xcodeproj/project.pbxproj"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    let mut hints = named(inputs, &["projects"]);
    if hints.is_empty() {
        hints = under(".", &["**/*.xcodeproj/project.pbxproj"]);
    }
    hints.extend(under(".", &["**/Package.resolved"]));
    if inputs["imports"] != false {
        hints.extend(under(".", &["**/*.swift"]));
    }
    hints
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
