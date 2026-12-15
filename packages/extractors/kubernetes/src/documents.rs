//! The objects in a set of manifests' YAML documents, and what was skipped reading them.

use crate::object::Object;
use anyhow::{Result, bail};
use projections_extractor_sdk::{parse_yaml_documents, without_bom};
use serde_json::Value;
use std::collections::BTreeMap;

/// One file of manifests.
pub struct Manifest {
    pub path: String,
    pub text: String,
    /// Selected by a glob, so it may not be a manifest at all: one that can't be read is skipped rather than a failure.
    selected: bool,
}

impl Manifest {
    /// A file a glob selected.
    pub fn selected(path: &str, text: String) -> Self {
        Manifest {
            path: path.to_owned(),
            text,
            selected: true,
        }
    }

    /// The file the definition names as rendered manifests, which must be readable.
    pub fn rendered(path: &str, text: String) -> Self {
        Manifest {
            path: path.to_owned(),
            text,
            selected: false,
        }
    }
}

/// Whether `file` is in the `templates` directory of a Helm chart among `files`: a Go template, not a manifest.
pub fn in_chart_templates(file: &str, files: &[String]) -> bool {
    file.match_indices("templates/")
        .filter(|(at, _)| *at == 0 || file[..*at].ends_with('/'))
        .any(|(at, _)| files.contains(&format!("{}Chart.yaml", &file[..at])))
}

/// Whether a YAML text declares a Kubernetes object, as the built-in reads one.
pub fn declares_object(text: &str) -> bool {
    parse_yaml_documents(without_bom(text), "manifest").is_ok_and(|documents| {
        documents
            .iter()
            .flat_map(items)
            .any(|value| Object::read(value, None, "", None).is_some())
    })
}

/// A document's objects: a `List`'s items, through any depth, else the document itself.
fn items(value: &Value) -> Vec<&Value> {
    match value["items"].as_array() {
        Some(list) if value["kind"].as_str().is_some_and(|kind| kind.ends_with("List")) => list.iter().flat_map(items).collect(),
        _ => vec![value],
    }
}

/// Whether a text that isn't valid YAML was meant as an object: a top-level `apiVersion` and `kind`.
fn looks_like_object(text: &str) -> bool {
    let has = |key: &str| text.lines().any(|line| line.starts_with(key));
    has("apiVersion:") && has("kind:")
}

/// The first line of each document, found by its `---` separators; used only to locate evidence, so `None` for each
/// when the split disagrees with the parser.
fn lines(text: &str, count: usize) -> Vec<Option<usize>> {
    let mut starts = vec![];
    let mut blank = true;
    let mut start = None;
    for (index, line) in text.lines().enumerate() {
        if line == "---" || line.starts_with("--- ") {
            if !blank || start.is_some() {
                starts.push(start);
            }
            (start, blank) = (Some(index + 2), true);
        } else if !line.trim().is_empty() && !line.starts_with('#') && blank {
            (start, blank) = (Some(index + 1), false);
        }
    }
    starts.push(start);
    if starts.len() == count { starts } else { vec![None; count] }
}

/// Every object in `manifests`, in order, each once: of several with one ID, the first is kept. And what was skipped:
/// files that look like manifests but aren't valid YAML, and repeated objects.
pub(crate) fn read(manifests: &[Manifest], namespace: Option<&str>) -> Result<(Vec<Object>, Vec<String>)> {
    let mut objects = vec![];
    let mut skipped = vec![];
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for manifest in manifests {
        let text = without_bom(&manifest.text);
        let documents = match parse_yaml_documents(text, &manifest.path) {
            Ok(documents) => documents,
            Err(_) if manifest.selected => {
                if looks_like_object(text) {
                    skipped.push(unreadable(&manifest.path, text));
                }
                continue;
            }
            Err(error) if text.contains("{{") => {
                bail!("{error:#}. {} looks like a template; render it first", manifest.path)
            }
            Err(error) => return Err(error),
        };
        let lines = lines(text, documents.len());
        for (document, line) in documents.iter().zip(lines) {
            for value in items(document) {
                let Some(object) = Object::read(value, namespace, &manifest.path, line) else {
                    continue;
                };
                let id = object.id();
                if let Some(first) = seen.get(&id) {
                    skipped.push(format!("`{id}` in `{}`, already declared in `{first}`", manifest.path));
                    continue;
                }
                seen.insert(id, manifest.path.clone());
                objects.push(object);
            }
        }
    }
    Ok((objects, skipped))
}

/// What to say of a manifest that isn't valid YAML. The parser's message may quote the text, so it isn't repeated.
fn unreadable(path: &str, text: &str) -> String {
    let template = if text.contains("{{") { "; it looks like a template" } else { "" };
    format!("`{path}`, which isn't valid YAML{template}")
}
