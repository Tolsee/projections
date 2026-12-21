//! The objects in a set of manifests' YAML documents, and what was skipped reading them.

use crate::object::Object;
use crate::values::values;
use anyhow::{Error, Result, anyhow};
use projections_extractor_sdk::{parse_yaml_documents, without_bom};
use regex::Regex;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// One file of manifests.
pub struct Manifest {
    pub path: String,
    pub text: String,
    /// Selected by a glob, so it may not be a manifest at all: one that can't be read is skipped rather than a failure.
    selected: bool,
    /// The chart Helm rendered it from.
    chart: Option<Chart>,
}

/// What a chart's rendered manifests are read with.
pub(crate) struct Chart {
    /// What rendering the same chart again wrote.
    pub again: String,
    /// The chart's directory, and the file that stands for a template the revision doesn't have (a packaged
    /// dependency's).
    pub directory: String,
    pub file: String,
    /// The revision's files in the chart.
    pub files: BTreeSet<String>,
}

impl Manifest {
    /// A file a glob selected.
    pub fn selected(path: &str, text: String) -> Self {
        Manifest {
            path: path.to_owned(),
            text,
            selected: true,
            chart: None,
        }
    }

    /// The file the definition names as rendered manifests, which must be readable.
    pub fn rendered(path: &str, text: String) -> Self {
        Manifest {
            path: path.to_owned(),
            text,
            selected: false,
            chart: None,
        }
    }

    /// What Helm rendered from a chart, read as `label`.
    pub(crate) fn helm(label: String, text: String, chart: Chart) -> Self {
        Manifest {
            path: label,
            text,
            selected: false,
            chart: Some(chart),
        }
    }

    /// The file an object is declared in and the line its document starts at. Helm names the template that each
    /// document of a chart comes from (`# Source: shop/templates/api.yaml`), where no line of the rendered text is.
    fn declared(&self, text: &[&str], line: Option<usize>) -> (String, Option<usize>) {
        let Some(chart) = &self.chart else {
            return (self.path.clone(), line);
        };
        let before = line.map_or(&[][..], |line| &text[..line - 1]);
        let template = before
            .iter()
            .rev()
            .take_while(|line| line.starts_with('#') || line.trim().is_empty())
            .find_map(|line| line.strip_prefix("# Source: "))
            .and_then(|source| source.split_once('/'))
            .map(|(_, file)| format!("{}{file}", chart.directory))
            .filter(|file| chart.files.contains(file));
        (template.unwrap_or_else(|| chart.file.clone()), None)
    }
}

/// Whether `file` is in the `templates` directory of a Helm chart among `files`: a Go template, not a manifest.
pub fn in_chart_templates(file: &str, files: &[String]) -> bool {
    file.match_indices("templates/")
        .filter(|(at, _)| *at == 0 || file[..*at].ends_with('/'))
        .any(|(at, _)| files.contains(&format!("{}Chart.yaml", &file[..at])))
}

/// Whether the YAML file `path`, one of `files`, declares a Kubernetes object, as the built-in reads one: a Helm
/// chart's templates declare none.
pub fn declares_object(path: &str, files: &[String], text: &str) -> bool {
    !in_chart_templates(path, files)
        && text.contains("apiVersion")
        && parse_yaml_documents(without_bom(text), "manifest").is_ok_and(|documents| {
            documents
                .iter()
                .flat_map(items)
                .any(|value| Object::read(&value, None, "", None).is_some())
        })
}

/// A document's objects: a list's items, through any depth, else the document itself. A list of one kind (`PodList`)
/// says its items' kind and API version, which they may leave out. A list has no name, so a custom resource whose kind
/// ends in `List` isn't one.
fn items(value: &Value) -> Vec<Cow<'_, Value>> {
    let kind = value["kind"].as_str().and_then(|kind| kind.strip_suffix("List"));
    let (Some(kind), Some(list), None) = (kind, value["items"].as_array(), value["metadata"]["name"].as_str()) else {
        return vec![Cow::Borrowed(value)];
    };
    let complete = |item: &Value| kind.is_empty() || !item.is_object() || (!item["kind"].is_null() && !item["apiVersion"].is_null());
    let mut found = vec![];
    for item in list {
        if complete(item) {
            found.extend(items(item));
            continue;
        }
        let mut item = item.clone();
        for (field, given) in [("kind", json!(kind)), ("apiVersion", value["apiVersion"].clone())] {
            if item[field].is_null() {
                item[field] = given;
            }
        }
        found.push(Cow::Owned(item));
    }
    found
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
    let mut generated: BTreeMap<String, usize> = BTreeMap::new();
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
            Err(error) => return Err(invalid(manifest, text, &error)),
        };
        let lines = lines(text, documents.len());
        let written: Vec<&str> = text.lines().collect();
        for (document, line) in documents.iter().zip(lines) {
            let (source, line) = manifest.declared(&written, line);
            for value in items(document) {
                let Some(mut object) = Object::read(&value, namespace, &source, line) else {
                    continue;
                };
                if object.generated() {
                    // Two objects with one prefix get names of their own, so neither repeats the other.
                    let count = generated.entry(object.id()).or_insert(0);
                    *count += 1;
                    object.occurrence = *count;
                }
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

/// What differs between two renders of one chart, whose templates make some values up (a random password's checksum, a
/// certificate): the fields that do, by object, and how many objects' names do.
#[derive(Default)]
pub(crate) struct Unstable {
    pub values: BTreeMap<String, BTreeSet<String>>,
    pub names: usize,
}

/// What of `manifests` differs when they are rendered again.
pub(crate) fn unstable(manifests: &[Manifest], namespace: Option<&str>) -> Result<Unstable> {
    let mut unstable = Unstable::default();
    for manifest in manifests {
        let Some(chart) = manifest.chart.as_ref().filter(|chart| chart.again != manifest.text) else {
            continue;
        };
        // Read as the chart's own rendering is, so a failure says the same of it.
        let rendering = || Chart {
            again: String::new(),
            directory: chart.directory.clone(),
            file: chart.file.clone(),
            files: chart.files.clone(),
        };
        let objects = |text: &str| read(&[Manifest::helm(manifest.path.clone(), text.to_owned(), rendering())], namespace);
        let again: BTreeMap<String, Object> = objects(&chart.again)?.0.into_iter().map(|object| (object.id(), object)).collect();
        for object in objects(&manifest.text)?.0 {
            let Some(other) = again.get(&object.id()) else {
                unstable.names += 1;
                continue;
            };
            let (once, twice) = (values(&object), values(other));
            let differ: BTreeSet<String> = once
                .keys()
                .chain(twice.keys())
                .filter(|path| once.get(*path) != twice.get(*path))
                .cloned()
                .collect();
            if !differ.is_empty() {
                unstable.values.insert(object.id(), differ);
            }
        }
    }
    Ok(unstable)
}

/// The failure of rendered manifests that aren't valid YAML: where, and not the parser's own message, which may quote
/// a Secret's value.
fn invalid(manifest: &Manifest, text: &str, error: &Error) -> Error {
    let path = &manifest.path;
    let position = Regex::new(r" at line \d+ column \d+$").expect("valid pattern");
    let message = format!("{error:#}");
    let position = position.find(&message).map_or("", |found| found.as_str());
    // What Helm rendered may hold another tool's templates, such as an alert's.
    let template = if manifest.chart.is_none() && text.contains("{{") {
        ". It looks like a template; render it first"
    } else {
        ""
    };
    anyhow!("{path} isn't valid YAML{position}{template}")
}

/// What to say of a manifest that isn't valid YAML. The parser's message may quote the text, so it isn't repeated.
fn unreadable(path: &str, text: &str) -> String {
    let template = if text.contains("{{") { "; it looks like a template" } else { "" };
    format!("`{path}`, which isn't valid YAML{template}")
}
