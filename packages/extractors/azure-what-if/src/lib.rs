//! Azure infrastructure graph, from an Azure Resource Manager what-if result.
//!
//! One extraction is the resources a deployment leaves in its scope: every resource ARM predicts, with the change that
//! gets it there, contained by its resource group and parent resource and joined by the resource IDs in its
//! properties. See `docs/models/infrastructure-model.md`.
//!
//! The built-in is composable (see docs/design/decomposable-built-ins.md): everything it extracts is the public
//! `projections-extractor-arm` library, and its extraction is that library's default composition,
//! `extract(cx, defaults())`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_arm::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub use projections_extractor_arm::VOCABULARY;

pub const ID: &str = "azure-what-if";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Azure infrastructure",
        description: "Azure resources, containment and references, with each resource's what-if change",
        schema: "architecture/v0",
        renderer: "infrastructure",
        trust: Trust::WhenExecutingTools,
        access: projections_extractor_sdk::Access::Checkout,
        determinism: projections_extractor_sdk::Determinism::Environmental,
        inputs: json!({
            "whatIfJsonPath":"Pre-exported `az deployment … what-if --no-pretty-print` result; read without running Azure CLI",
            "templateJsonPath":"Optional compiled ARM template (`bicep build` output) whose dependsOn adds dependencies",
            "templateFile":"Bicep or ARM template to run what-if for (requires --trust and an Azure CLI login)",
            "scope":"Deployment scope for templateFile: group (default), sub, mg or tenant",
            "resourceGroup":"Resource group (scope group)",
            "subscription":"Subscription name or ID; default the CLI's current subscription",
            "managementGroupId":"Management group (scope mg)",
            "location":"Deployment location (scopes sub, mg and tenant)",
            "mode":"Incremental (default) or Complete (scope group)",
            "parameters":"Parameter files (repository-relative) or name=value pairs",
            "azPath":"Azure CLI executable; default `az`"
        }),
        template_inputs: Some(json!({"whatIfJsonPath":".projections/inputs/what-if.json"})),
        template_execution: None,
        detects: &["*.bicep", "**/*.bicep"],
    }
}

pub fn requires_trust(inputs: &Value) -> bool {
    inputs.get("whatIfJsonPath").is_none()
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    let mut hints: Vec<String> = named(inputs, &["whatIfJsonPath", "templateJsonPath", "templateFile", "parameters"])
        .into_iter()
        .filter(|path| !path.contains('='))
        .collect();
    if inputs.get("whatIfJsonPath").is_none() {
        let directory = path(inputs, "templateFile").map_or_else(|| ".".to_owned(), |file| parent(&file));
        hints.extend(under(&directory, &["**/*.bicep", "**/*.bicepparam"]));
    }
    hints
}

/// The programs this extractor runs with `inputs`, which `projections doctor` and `explore` check are installed.
pub fn programs(inputs: &Value) -> Vec<projections_extractor_sdk::Program> {
    if inputs.get("whatIfJsonPath").is_some() {
        return Vec::new();
    }
    vec![projections_extractor_sdk::Program::named(
        inputs,
        "azPath",
        "az",
        "install the Azure CLI (https://learn.microsoft.com/cli/azure/install-azure-cli)",
    )]
}

/// The default composition of the `arm` library's passes.
pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
