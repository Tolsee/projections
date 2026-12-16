//! Reading `projections.scenarios` documents: each one's fields, its scenarios and what they name, resolved relative
//! to it, with their extractions normalized and their comparisons made by the runner's comparison service.

use crate::{
    COMPARATOR_FIELDS, CUSTOM_RENDERER, Comparison, Content, DEFAULT_COMPARATOR, DOCUMENT_FIELDS, Document, FORMAT, MANIFEST,
    MAX_COMPARATOR_BYTES, MAX_DOCUMENT_BYTES, MAX_RENDERER_IDENTIFIER, MAX_RENDERER_NAME, MAX_SCENARIOS, Renderer, SAVED_EXTRACTION,
    SCENARIO_FIELDS, Scenario,
};
use anyhow::{Context as _, Result, bail, ensure};
use projections_extractor_sdk::{ComparisonRequest, Context, normalize_extraction, object, review};
use serde_json::{Map, Value, json};

/// The `projections.scenarios` document at `path`, parsed, at most [`MAX_DOCUMENT_BYTES`]; `None` for a file of
/// another format, which is left out with a diagnostic. A document of another version fails.
pub fn read_document(cx: &Context, path: &str) -> Result<Option<Value>> {
    let bytes = cx.read_bytes(path, MAX_DOCUMENT_BYTES)?;
    let text = std::str::from_utf8(&bytes).with_context(|| format!("{path} is not UTF-8"))?;
    let document = projections_extractor_sdk::parse_json(text).with_context(|| format!("{path} is not valid JSON"))?;
    if document.get("format").and_then(Value::as_str) != Some(FORMAT) {
        cx.diagnose(&format!("{path} is not a {FORMAT} document; left out"));
        return Ok(None);
    }
    ensure!(
        document["version"] == 0,
        "{path}: unsupported scenarios version {}",
        document["version"]
    );
    Ok(Some(document))
}

/// A document being read: what it names is resolved relative to it, and read from the revision `cx` examines.
pub struct Source<'a> {
    pub cx: &'a Context,
    /// The document's project-relative path.
    pub path: &'a str,
}

impl Source<'_> {
    /// The document `document` (as [`read_document`] returns it) with each of its scenarios, in order. It fails,
    /// naming the document and the scenario, on an unknown field, a scenario ID that is listed twice or isn't
    /// filename-safe ([`is_scenario_id`]), or a scenario that isn't valid ([`Source::scenario`]).
    pub fn document(&self, document: &Value) -> Result<Document> {
        let path = self.path;
        let fields = object(document, path)?;
        if let Some(unknown) = fields.keys().find(|name| !DOCUMENT_FIELDS.contains(&name.as_str())) {
            bail!("{path}: unknown field {unknown}");
        }
        let title = optional_text(document, "title", path)?;
        let listed = document["scenarios"]
            .as_array()
            .with_context(|| format!("{path}: scenarios must be an array"))?;
        ensure!(listed.len() <= MAX_SCENARIOS, "{path} has more than {MAX_SCENARIOS} scenarios");
        let renderer = match document.get("renderer") {
            Some(renderer) => Some(self.renderer(renderer, &format!("{path}.renderer"))?),
            None => None,
        };
        let repository_path = self.cx.repository_path(path)?;
        let mut scenarios = vec![];
        let mut seen = std::collections::BTreeSet::new();
        for (index, scenario) in listed.iter().enumerate() {
            let label = format!("{path}: scenarios[{index}]");
            let id = scenario["id"].as_str().with_context(|| format!("{label}.id must be a string"))?;
            ensure!(
                is_scenario_id(id),
                "{label}.id must be filename-safe: letters, digits, `.`, `_` and `-`"
            );
            ensure!(seen.insert(id), "{path}: scenario {id} is listed twice");
            let scenario = self
                .scenario(id, scenario, title.unwrap_or(path), renderer.as_ref())
                .with_context(|| format!("{path}: scenario {id}"))?;
            scenarios.push(scenario);
        }
        Ok(Document {
            path: path.to_owned(),
            repository_path,
            title: title.map(str::to_owned),
            renderer,
            scenarios,
            data: Map::new(),
        })
    }

    /// The scenario `id` of the document, `scenario` as it lists it: grouped under `document_title` unless it names
    /// its group, and drawn by `default_renderer` unless it names its renderer. It has an extraction, or a before and
    /// after compared by its comparator ([`Source::compare`]) with the Engine's review of their comparison.
    pub fn scenario(&self, id: &str, scenario: &Value, document_title: &str, default_renderer: Option<&Renderer>) -> Result<Scenario> {
        let fields = object(scenario, "scenario")?;
        if let Some(unknown) = fields.keys().find(|name| !SCENARIO_FIELDS.contains(&name.as_str())) {
            bail!("unknown field {unknown}");
        }
        let title = optional_text(scenario, "title", "scenario")?.context("title is required")?;
        let renderer = match scenario.get("renderer") {
            Some(renderer) => self.renderer(renderer, "renderer")?,
            None => default_renderer
                .cloned()
                .context("names no renderer, and its document names none")?,
        };
        let group = optional_text(scenario, "group", "scenario")?.unwrap_or(document_title);
        let description = optional_text(scenario, "description", "scenario")?;
        let presentation = match scenario.get("presentation") {
            Some(presentation) => {
                object(presentation, "presentation")?;
                Some(presentation.clone())
            }
            None => None,
        };
        let content = match (scenario.get("extraction"), scenario.get("before"), scenario.get("after")) {
            (Some(extraction), None, None) => {
                ensure!(scenario.get("comparator").is_none(), "comparator requires before and after");
                Content::Extraction(self.extraction(extraction, "extraction")?)
            }
            (None, Some(before), Some(after)) => {
                let before = self.extraction(before, "before")?;
                let after = self.extraction(after, "after")?;
                ensure!(before["schema"] == after["schema"], "before and after must share one domain schema");
                let (comparator, comparison) = self.compare(scenario.get("comparator"), &before, &after)?;
                let review = review(&comparison)?;
                Content::Comparison(Comparison {
                    before,
                    after,
                    comparator,
                    comparison,
                    review,
                })
            }
            (Some(_), _, _) => bail!("has either extraction or before and after, not both"),
            _ => bail!("requires extraction, or before and after"),
        };
        Ok(Scenario {
            id: id.to_owned(),
            title: title.to_owned(),
            renderer,
            group: group.to_owned(),
            description: description.map(str::to_owned),
            presentation,
            content,
            data: Map::new(),
        })
    }

    /// A renderer name, or a custom bundle: `{"bundle": "<directory>"}`, named by its manifest when the revision has it.
    pub fn renderer(&self, value: &Value, label: &str) -> Result<Renderer> {
        if let Some(name) = value.as_str() {
            ensure!(
                is_renderer_identifier(name),
                "{label} must be a renderer name: 1 to 100 letters, digits, `.`, `_` and `-`, starting with a letter or digit"
            );
            return Ok(Renderer {
                name: name.to_owned(),
                bundle: None,
            });
        }
        let fields = object(value, label)?;
        ensure!(
            fields.len() == 1 && fields.contains_key("bundle"),
            "{label} must be a renderer name or {{\"bundle\": \"<directory>\"}}"
        );
        let bundle = self.resolve(&value["bundle"], &format!("{label}.bundle"))?;
        let manifest = format!("{bundle}/{MANIFEST}");
        let name = if self.cx.exists(&manifest)? {
            self.cx.read_json(&manifest)?["name"]
                .as_str()
                .filter(|name| is_renderer_name(name))
                .map(str::to_owned)
        } else {
            None
        };
        Ok(Renderer {
            name: name.unwrap_or_else(|| CUSTOM_RENDERER.to_owned()),
            bundle: Some(self.cx.repository_path(&bundle)?),
        })
    }

    /// An inline extraction, or a path to a JSON file holding one or a saved `projections.extraction` document;
    /// normalized by the Engine.
    pub fn extraction(&self, value: &Value, label: &str) -> Result<Value> {
        let raw = if value.is_object() {
            value.clone()
        } else {
            let path = self.resolve(value, label)?;
            let bytes = self.cx.read_bytes(&path, MAX_DOCUMENT_BYTES)?;
            let text = std::str::from_utf8(&bytes).with_context(|| format!("{label} {path} is not UTF-8"))?;
            let document = projections_extractor_sdk::parse_json(text).with_context(|| format!("{label} {path} is not valid JSON"))?;
            match document.get("format").and_then(Value::as_str) {
                Some(SAVED_EXTRACTION) => document["extraction"].clone(),
                Some(format) => bail!("{label} {path} is a {format} document, not an extraction"),
                None => document,
            }
        };
        normalize_extraction(&raw).with_context(|| format!("{label} is not a valid extraction"))
    }

    /// The comparison of `before` and `after` by the scenario's comparator, and its name: `default`, or the
    /// comparator file's repository-relative path. A comparator file is data, read from this revision.
    pub fn compare(&self, value: Option<&Value>, before: &Value, after: &Value) -> Result<(String, Value)> {
        let empty = json!({});
        let (file, options) = match value {
            None => (None, &empty),
            Some(Value::String(_)) => (value, &empty),
            Some(comparator) => {
                let fields = object(comparator, "comparator")?;
                if let Some(unknown) = fields.keys().find(|name| !COMPARATOR_FIELDS.contains(&name.as_str())) {
                    bail!("comparator has an unknown field {unknown}");
                }
                let options = comparator.get("options").unwrap_or(&empty);
                object(options, "comparator.options")?;
                (comparator.get("file"), options)
            }
        };
        let Some(file) = file else {
            let comparison = self.cx.compare(&ComparisonRequest {
                before,
                after,
                options,
                file: None,
            })?;
            return Ok((DEFAULT_COMPARATOR.to_owned(), comparison));
        };
        let path = self.resolve(file, "comparator")?;
        ensure!(
            is_comparator_file(&path),
            "comparator must name a comparator file: `comparator.yaml`, or a name ending in `.comparator.yaml` (or `.yml`)"
        );
        let rules = self.cx.read_bytes(&path, MAX_COMPARATOR_BYTES)?;
        let repository = self.cx.repository_path(&path)?;
        let comparison = self.cx.compare(&ComparisonRequest {
            before,
            after,
            options,
            file: Some((&repository, &rules)),
        })?;
        Ok((repository, comparison))
    }

    /// A path the document names, relative to it, as a normalized project-relative path. It may use `..` but never
    /// leave the project, and is never absolute or a URL.
    pub fn resolve(&self, value: &Value, label: &str) -> Result<String> {
        let written = value.as_str().with_context(|| format!("{label} must be a relative path"))?;
        ensure!(
            !written.is_empty() && !written.starts_with('/') && !written.contains('\\') && !written.contains(':'),
            "{label} must be a relative path, never absolute or a URL: {written}"
        );
        let mut parts: Vec<&str> = self.path.split('/').collect();
        parts.pop();
        for part in written.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    ensure!(parts.pop().is_some(), "{label} {written} leaves the project");
                }
                part => parts.push(part),
            }
        }
        ensure!(!parts.is_empty(), "{label} {written} names the project itself");
        Ok(parts.join("/"))
    }
}

/// Whether `id` is a scenario ID: nonempty and filename-safe, only ASCII letters, digits, `.`, `_` and `-`.
pub fn is_scenario_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Whether `path` names a comparator file: `comparator.yaml` (a projection
/// folder's) or `<name>.comparator.yaml`, or either as `.yml`.
pub fn is_comparator_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    ["comparator.yaml", "comparator.yml"]
        .iter()
        .any(|file| name == *file || name.ends_with(&format!(".{file}")))
}

/// Whether `name` is the scenarios schema's renderer `Identifier`: 1 to [`MAX_RENDERER_IDENTIFIER`] ASCII letters,
/// digits, `.`, `_` and `-`, starting with a letter or digit. A name no built-in renderer has is the gallery's to
/// report, per scenario.
pub fn is_renderer_identifier(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=MAX_RENDERER_IDENTIFIER).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// Whether `name` is a renderer manifest's `name`: stricter than an identifier, as hosts register it, 1 to
/// [`MAX_RENDERER_NAME`] lowercase ASCII letters, digits and `-`, starting with a letter or digit.
pub fn is_renderer_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=MAX_RENDERER_NAME).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

/// The nonempty text of `value`'s `field`, or `None` without one; anything else fails, naming `label.field`.
pub fn optional_text<'a>(value: &'a Value, field: &str, label: &str) -> Result<Option<&'a str>> {
    match value.get(field) {
        None => Ok(None),
        Some(Value::String(text)) if !text.trim().is_empty() => Ok(Some(text)),
        Some(_) => bail!("{label}.{field} must be a nonempty string"),
    }
}
