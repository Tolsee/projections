//! Kubernetes resources: the objects a repository's manifests declare, read statically as `architecture/v0` resources,
//! and the references between them.
//!
//! The built-in is composable (see docs/design/built-ins-from-public-parts.md): everything it extracts is the public
//! `projections-extractor-kubernetes` library, and its extraction is that library's default composition,
//! `collect(cx, defaults)`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_kubernetes::{DEFAULT_PATHS, collect as compose, defaults};
use projections_extractor_kubernetes_rendering::helm_program;
use projections_extractor_sdk::{Access, Context, Descriptor, Determinism, Program, Trust};
use serde_json::{Value, json};

pub use projections_extractor_kubernetes::declares_object;

pub const ID: &str = "kubernetes-resources";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Kubernetes resources",
        description: "The objects a repository's Kubernetes manifests declare, by namespace, and the references between them (Ingresses, Services, workloads, configuration, autoscalers and role bindings), read from plain manifests, rendered ones or a Helm chart",
        schema: "architecture/v0",
        renderer: "infrastructure",
        trust: Trust::WhenExecutingTools,
        access: Access::Files,
        determinism: Determinism::Pure,
        inputs: json!({
            "paths": "Array of globs selecting the manifests to read; default every .yaml and .yml file. Files without Kubernetes objects, and Helm charts' templates, are skipped",
            "exclude": "Array of globs to skip",
            "renderedManifestsPath": "A file of rendered manifests (helm template or kustomize build output) to read instead of paths: a committed one, or one CI writes that execution.buildOutputs declares",
            "helm": "{chart, values?, releaseName?, namespace?, helmPath?}: render a chart in the repository with helm template (requires trust), and read paths only when it is set too",
            "namespace": "Namespace of the objects that name none, by default helm.namespace; custom resources are left without one"
        }),
        template_inputs: None,
        template_execution: None,
        // Explore keeps the files that declare an object.
        detects: &["**/*.yaml", "**/*.yml"],
    }
}

/// Reading files needs no trust; running Helm does.
pub fn requires_trust(inputs: &Value) -> bool {
    inputs.get("helm").is_some_and(|value| !value.is_null())
}

/// The programs this extractor runs with `inputs`, which `projections doctor` and `explore` check are installed.
pub fn programs(inputs: &Value) -> Vec<Program> {
    helm_program(inputs).into_iter().collect()
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    if let Some(rendered) = path(inputs, "renderedManifestsPath") {
        return vec![rendered];
    }
    let mut hints = globs(inputs, &["paths"]);
    hints.extend(projections_extractor_kubernetes_rendering::relevance(inputs));
    if hints.is_empty() { under(".", &DEFAULT_PATHS) } else { hints }
}

/// The default pipeline of the `kubernetes` library's stages.
pub fn collect(cx: &Context) -> Result<Value> {
    compose(cx, defaults)
}
