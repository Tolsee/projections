//! The manifests to read: rendered by helm or kustomize, an already rendered
//! file, or the repository's YAML files that mention `TracingPolicy`.

use crate::options::{Helm, Kustomize, Sources, check_sources, entries};
use anyhow::{Context as _, Result};
use projections_extractor_kubernetes_rendering::{Chart, Rendered, render_chart, render_kustomization};
use projections_extractor_sdk::{Context, globs, read_source};
use serde_json::{Value, json};
use std::path::Path;

/// The globs read without `inputs.paths`.
pub const DEFAULT_PATHS: &[&str] = &["**/*.yaml", "**/*.yml"];

/// One file of manifests.
pub struct Source {
    /// The file's path, or the command that rendered it (`helm template deploy/tetragon`).
    pub label: String,
    /// Its manifests' YAML.
    pub text: String,
    /// Selected by a glob, so it may be a file of another kind that only mentions policies.
    pub globbed: bool,
}

/// Renders a chart and a kustomization with the user's own tools, without a shell.
fn rendered(helm: Option<&Helm>, kustomize: Option<&Kustomize>, cx: &Context) -> Result<Vec<Source>> {
    let mut sources = vec![];
    if let Some(helm) = helm {
        let chart = Chart {
            chart: helm.chart.as_deref().context("inputs.helm.chart is required")?,
            helm_path: helm.helm_path.as_deref(),
            release_name: helm.release_name.as_deref(),
            namespace: helm.namespace.as_deref(),
            values: &helm.values,
        };
        // A revision without the chart (before it was added) renders nothing from it.
        sources.extend(render_chart(cx, &chart)?);
    }
    if let Some(kustomize) = kustomize {
        let directory = kustomize.path.as_deref().context("inputs.kustomize.path is required")?;
        sources.extend(render_kustomization(cx, directory, kustomize.kustomize_path.as_deref())?);
    }
    let source = |rendered: Rendered| Source {
        label: rendered.label,
        text: rendered.text,
        globbed: false,
    };
    Ok(sources.into_iter().map(source).collect())
}

/// The declared globs `patterns` (each checked as an entry of the input `label` is) that match some file of the
/// revision. One that matches none (the revision predates what it selects) is recorded as missing; when they select
/// the policies themselves (`subject`), they are the anchors of the extraction's subject
/// ([`Context::subject_matches`]).
pub fn matching(cx: &Context, files: &[String], patterns: &[String], label: &str, subject: bool) -> Result<Value> {
    entries(patterns, label)?;
    let mut present = vec![];
    for pattern in patterns {
        let matches = if subject {
            cx.subject_matches(pattern, files)?
        } else {
            let glob = projections_extractor_sdk::glob(pattern)?;
            let matches = files.iter().any(|file| glob.is_match(file));
            if !matches {
                cx.missing_input(pattern);
            }
            matches
        };
        if matches {
            present.push(pattern.clone());
        }
    }
    Ok(json!(present))
}

/// The manifests to read, and whether the policy set is present: whether any of
/// what selects it (rendered manifests, a chart, a kustomization, `paths` or the
/// default globs) exists at the revision.
pub fn sources(root: &Path, files: &[String], selection: &Sources, cx: &Context) -> Result<(Vec<Source>, bool)> {
    check_sources(selection)?;
    let (helm, kustomize, paths, exclude) = match selection {
        Sources::Rendered(path) => {
            if !cx.subject_exists(path)? {
                return Ok((vec![], false));
            }
            let source = Source {
                label: path.to_owned(),
                text: read_source(root, path)?,
                globbed: false,
            };
            return Ok((vec![source], true));
        }
        Sources::Selected {
            helm,
            kustomize,
            paths,
            exclude,
        } => (helm, kustomize, paths, exclude),
    };
    let renders = helm.is_some() || kustomize.is_some();
    let mut sources = rendered(helm.as_ref(), kustomize.as_ref(), cx)?;
    let rendered = !sources.is_empty();
    let explicit = paths
        .as_deref()
        .map(|paths| matching(cx, files, paths, "inputs.paths", true))
        .transpose()?;
    // With a chart or kustomization, files are read only when `paths` selects them.
    if renders && explicit.is_none() {
        return Ok((sources, rendered));
    }
    // Every declared glob matches nothing: the revision has none of the policies yet.
    if explicit.as_ref().is_some_and(|paths| paths == &json!([])) {
        return Ok((sources, rendered));
    }
    let explicit = explicit.as_ref();
    let (include, globbed) = match explicit {
        Some(paths) => (globs(Some(paths), "inputs.paths")?, true),
        None => (
            globs(Some(&json!(DEFAULT_PATHS)), "paths")?,
            cx.subject_matches_any(DEFAULT_PATHS, files)?,
        ),
    };
    let exclude = globs(Some(&json!(exclude)), "inputs.exclude")?;
    let mut matched: Vec<&String> = files
        .iter()
        .filter(|file| include.iter().any(|glob| glob.is_match(file)))
        .filter(|file| !exclude.iter().any(|glob| glob.is_match(file)))
        .collect();
    matched.sort();
    for file in matched {
        let text = read_source(root, file)?;
        if text.contains("TracingPolicy") {
            sources.push(Source {
                label: file.clone(),
                text,
                globbed: true,
            });
        }
    }
    Ok((sources, rendered || globbed))
}
