//! Renders Kubernetes manifests with the user's own `helm` or `kustomize`, for the extractors that read them
//! (`kubernetes-resources`, `tetragon-policies`): without a shell, in the examined revision, and only with trust,
//! because a chart's post-renderers and a kustomization's plugins run code. Nothing is installed or downloaded.

use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, Program, execute, path, relevance, strings, text};
use serde_json::Value;
use std::collections::BTreeMap;

/// What a tool wrote.
pub struct Rendered {
    /// The command that rendered it, without its options: `helm template deploy/shop`.
    pub label: String,
    /// The manifests' YAML.
    pub text: String,
    argv: Vec<String>,
}

impl Rendered {
    fn run(cx: &Context, label: String, argv: Vec<String>) -> Result<Self> {
        let text = execute(cx, cx.root(), argv.clone(), None, BTreeMap::new(), true)?;
        Ok(Rendered { label, text, argv })
    }

    /// What the same command writes when it runs again: where it differs, the output isn't the revision's alone.
    pub fn again(&self, cx: &Context) -> Result<String> {
        execute(cx, cx.root(), self.argv.clone(), None, BTreeMap::new(), true)
    }
}

/// `name` of `inputs`, when it is given.
fn given<'a>(inputs: &'a Value, name: &str) -> Option<&'a Value> {
    inputs.get(name).filter(|value| !value.is_null())
}

/// The text `name` of `settings`, the input `label`, when it is given.
fn field(settings: &Value, name: &str, label: &str) -> Result<Option<String>> {
    given(settings, name)
        .map(|value| text(value, &format!("{label}.{name}")).map(str::to_owned))
        .transpose()
}

/// `relative`, once it is known to stay inside the repository.
fn inside(cx: &Context, relative: &str) -> Result<String> {
    path(cx.root(), relative, false, false)?;
    Ok(relative.to_owned())
}

/// `helm template` of the chart `inputs.helm` names (`{chart, values?, releaseName?, namespace?, helmPath?}`), with the
/// values files the revision has; `None` without that input, or when the revision has no such chart (before it was
/// added).
pub fn helm_template(cx: &Context, inputs: &Value) -> Result<Option<Rendered>> {
    let Some(helm) = given(inputs, "helm") else {
        return Ok(None);
    };
    cx.require_trust()?;
    let chart = field(helm, "chart", "inputs.helm")?.context("inputs.helm.chart is required")?;
    let present = cx.subject_exists(&chart)?;
    // Every values file the revision lacks is recorded as missing, whether or not it has the chart.
    let mut values = vec![];
    if let Some(files) = given(helm, "values") {
        for file in strings(files, "inputs.helm.values")? {
            if cx.input_exists(&file)? {
                values.extend(["--values".into(), inside(cx, &file)?]);
            }
        }
    }
    if !present {
        return Ok(None);
    }
    let chart = inside(cx, &chart)?;
    let mut argv = vec![
        field(helm, "helmPath", "inputs.helm")?.unwrap_or_else(|| "helm".into()),
        "template".into(),
        field(helm, "releaseName", "inputs.helm")?.unwrap_or_else(|| "release".into()),
        chart.clone(),
        "--skip-tests".into(),
    ];
    if let Some(namespace) = field(helm, "namespace", "inputs.helm")? {
        argv.extend(["--namespace".into(), namespace]);
    }
    argv.extend(values);
    Rendered::run(cx, format!("helm template {chart}"), argv).map(Some)
}

/// `kustomize build` of the kustomization `inputs.kustomize` names (`{path, kustomizePath?}`); `None` without that
/// input, or when the revision has no such directory.
pub fn kustomize_build(cx: &Context, inputs: &Value) -> Result<Option<Rendered>> {
    let Some(kustomize) = given(inputs, "kustomize") else {
        return Ok(None);
    };
    cx.require_trust()?;
    let directory = field(kustomize, "path", "inputs.kustomize")?.context("inputs.kustomize.path is required")?;
    if !cx.subject_exists(&directory)? {
        return Ok(None);
    }
    let directory = inside(cx, &directory)?;
    let argv = vec![
        field(kustomize, "kustomizePath", "inputs.kustomize")?.unwrap_or_else(|| "kustomize".into()),
        "build".into(),
        directory.clone(),
    ];
    Rendered::run(cx, format!("kustomize build {directory}"), argv).map(Some)
}

/// The `helm` that `inputs` run, if they name a chart, which `projections doctor` and `explore` check is installed.
pub fn helm_program(inputs: &Value) -> Option<Program> {
    program(
        inputs,
        "helm",
        "helmPath",
        "helm.helmPath",
        "install Helm (https://helm.sh/docs/intro/install/)",
    )
}

/// The `kustomize` that `inputs` run, if they name a kustomization.
pub fn kustomize_program(inputs: &Value) -> Option<Program> {
    program(
        inputs,
        "kustomize",
        "kustomizePath",
        "kustomize.kustomizePath",
        "install kustomize (https://kubectl.docs.kubernetes.io/installation/kustomize/)",
    )
}

fn program(inputs: &Value, name: &str, path: &str, input: &'static str, install: &'static str) -> Option<Program> {
    let program = given(inputs, name)?.get(path).and_then(Value::as_str).unwrap_or(name);
    Some(Program {
        input: Some(input),
        ..Program::fixed(program, install)
    })
}

/// The relevance hints of what `inputs` render: the chart or kustomization, and the chart's values files.
pub fn relevance(inputs: &Value) -> Vec<String> {
    let mut hints: Vec<String> = [("helm", "chart"), ("kustomize", "path")]
        .iter()
        .filter_map(|(tool, directory)| relevance::path(&inputs[*tool], directory))
        .collect();
    hints.extend(relevance::named(&inputs["helm"], &["values"]));
    hints
}
