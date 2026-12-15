//! Kubernetes resources: the objects a repository's manifests declare, read statically as `architecture/v0` resources,
//! and the references between them.
//!
//! The built-in is composable (see docs/design/decomposable-built-ins.md): everything it extracts is the public
//! `projections-extractor-kubernetes` library, and its extraction is that library's default composition,
//! `collect(cx, defaults)`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_kubernetes::{DEFAULT_PATHS, collect as compose, defaults};
use projections_extractor_sdk::{Access, Context, Descriptor, Determinism, Trust};
use serde_json::{Value, json};

pub use projections_extractor_kubernetes::{declares_object, in_chart_templates};

pub const ID: &str = "kubernetes-resources";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Kubernetes resources",
        description: "The objects a repository's Kubernetes manifests declare, by namespace, and the references between them (Ingresses, Services, workloads, configuration, autoscalers and role bindings), read from plain or committed rendered YAML",
        schema: "architecture/v0",
        renderer: "infrastructure",
        trust: Trust::None,
        access: Access::Files,
        determinism: Determinism::Pure,
        inputs: json!({
            "paths": "Array of globs selecting the manifests to read; default every .yaml and .yml file. Files without Kubernetes objects, and Helm charts' templates, are skipped",
            "exclude": "Array of globs to skip",
            "renderedManifestsPath": "A committed file of rendered manifests (helm template or kustomize build output) to read instead of paths",
            "namespace": "Namespace of the objects that name none; custom resources are left without one"
        }),
        template_inputs: None,
        template_execution: None,
        // Explore keeps the files that declare an object.
        detects: &["**/*.yaml", "**/*.yml"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    if let Some(rendered) = path(inputs, "renderedManifestsPath") {
        return vec![rendered];
    }
    let paths = globs(inputs, &["paths"]);
    if paths.is_empty() { under(".", &DEFAULT_PATHS) } else { paths }
}

/// The default composition of the `kubernetes` library's passes.
pub fn collect(cx: &Context) -> Result<Value> {
    compose(cx, defaults)
}
