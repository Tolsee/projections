//! Tetragon runtime security policies: which kernel and user-space hooks `TracingPolicy` and
//! `TracingPolicyNamespaced` resources observe or enforce, under which conditions and for which workloads.
//!
//! The built-in is composable (see docs/design/decomposable-built-ins.md): everything it extracts is the public
//! `projections-extractor-tetragon` library, and its extraction is that library's default composition,
//! `extract(cx, defaults())`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_sdk::{Context, Descriptor, Trust};
use projections_extractor_tetragon::{defaults, extract};
use serde_json::{Value, json};

pub use projections_extractor_tetragon::{SCHEMA, VOCABULARY};

pub const ID: &str = "tetragon-policies";
pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Runtime security policies",
        description: "Kernel and user-space hooks that Tetragon tracing policies observe or enforce, with their conditions and the workloads they apply to",
        schema: SCHEMA,
        renderer: "runtime-policy",
        trust: Trust::WhenExecutingTools,
        access: projections_extractor_sdk::Access::Checkout,
        determinism: projections_extractor_sdk::Determinism::Environmental,
        inputs: json!({
            "paths":"Array of globs selecting YAML files to read; default every .yaml and .yml file (none when helm or kustomize is set). Files that don't mention TracingPolicy are skipped",
            "exclude":"Array of globs to skip",
            "namespace":"Namespace for TracingPolicyNamespaced resources and workloads that name none",
            "renderedManifestsPath":"A file of already rendered manifests (for example helm template output from CI) to read instead of paths",
            "helm":"{chart, values?, releaseName?, namespace?, helmPath?}: render a chart in the repository with helm template (requires trust)",
            "kustomize":"{path, kustomizePath?}: render a kustomization in the repository with kustomize build (requires trust)",
            "crdPath":"A file, or array of files, holding the TracingPolicy CRDs the repository deploys; policies are checked against them",
            "agentValuesPath":"The Tetragon Helm chart values file the repository deploys the agent with",
            "kernelProfilesPath":"A YAML or JSON file of kernel profiles ({profiles: [{name, kernel?, config?, symbols?, errorInjection?}]}) of the nodes policies load on",
            "workloadPaths":"Array of globs selecting Kubernetes workload manifests, to show which policies cover which workloads",
        }),
        template_inputs: Some(json!({"paths":["**/*.yaml","**/*.yml"]})),
        template_execution: None,
        // Explore keeps only the files with a policy document.
        detects: &["**/*.yaml", "**/*.yml"],
    }
}

pub fn requires_trust(inputs: &Value) -> bool {
    ["helm", "kustomize"]
        .iter()
        .any(|tool| inputs.get(*tool).is_some_and(|value| !value.is_null()))
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    // Policy and workload paths are globs; the rest name files.
    let mut hints = globs(inputs, &["paths", "workloadPaths"]);
    hints.extend(named(
        inputs,
        &["renderedManifestsPath", "crdPath", "agentValuesPath", "kernelProfilesPath"],
    ));
    let rendered = ["helm", "kustomize"]
        .iter()
        .filter_map(|tool| path(&inputs[*tool], if *tool == "helm" { "chart" } else { "path" }))
        .collect::<Vec<_>>();
    if inputs.get("paths").is_none() && inputs.get("renderedManifestsPath").is_none() && rendered.is_empty() {
        hints.extend(under(".", &["**/*.yaml", "**/*.yml"]));
    }
    hints.extend(rendered);
    // The values files a Helm chart is rendered with.
    hints.extend(named(&inputs["helm"], &["values"]));
    hints
}

/// The programs this extractor runs with `inputs`, which `projections doctor` and `explore` check are installed.
pub fn programs(inputs: &Value) -> Vec<projections_extractor_sdk::Program> {
    // Already rendered manifests are read instead, whatever would render them.
    if inputs.get("renderedManifestsPath").is_some_and(|value| !value.is_null()) {
        return Vec::new();
    }
    let tool = |name: &str, path: &str, input: &'static str, install: &'static str| {
        let settings = inputs.get(name).filter(|value| !value.is_null())?;
        let program = settings.get(path).and_then(Value::as_str).unwrap_or(name);
        Some(projections_extractor_sdk::Program {
            input: Some(input),
            ..projections_extractor_sdk::Program::fixed(program, install)
        })
    };
    [
        tool(
            "helm",
            "helmPath",
            "helm.helmPath",
            "install Helm (https://helm.sh/docs/intro/install/)",
        ),
        tool(
            "kustomize",
            "kustomizePath",
            "kustomize.kustomizePath",
            "install kustomize (https://kubectl.docs.kubernetes.io/installation/kustomize/)",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The default composition of the `tetragon` library's passes.
pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
