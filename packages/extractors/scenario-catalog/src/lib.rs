//! The core of the `renderer-scenarios` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: every `projections.scenarios` document in the revision, each scenario with the renderer that draws it and
//! its synthetic extraction, or its before and after, their comparison and the Engine's review of it, as `graph/v0`
//! with the `scenarios/v0` vocabulary. The `gallery` renderer presents them, nested; nothing here runs repository code.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Catalog`]: [`PASS_OPTIONS`] reads the
//! definition's inputs ([`Options`]), [`PASS_FILES`] selects the documents to read, [`PASS_DOCUMENTS`] reads each one
//! in turn ([`Document`]) with its scenarios ([`Scenario`]), their extractions and comparisons ([`Content`]), and
//! [`PASS_ENTITIES`] draws each document and the scenarios it lists. A team's conventions are passes of its own: one
//! after [`PASS_FILES`] can leave documents out, and one after [`PASS_DOCUMENTS`] can leave scenarios out or add to what
//! each scenario's or document's entity shows ([`Scenario::data`], [`Document::data`]). [`main`] runs a composition as
//! an extractor.
//!
//! ```no_run
//! use projections_extractor_scenario_catalog::{PASS_DOCUMENTS, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // The team's work-in-progress scenarios have IDs starting `wip-`; they aren't shown.
//!     let without_wip = Pass::new("without-wip", |catalog| {
//!         for document in &mut catalog.documents {
//!             document.scenarios.retain(|scenario| !scenario.id.starts_with("wip-"));
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_scenario_catalog::main(defaults().after(PASS_DOCUMENTS, [without_wip]))
//! }
//! ```

mod documents;
mod passes;

pub use documents::{Source, is_comparator_file, is_renderer_identifier, is_renderer_name, is_scenario_id, optional_text, read_document};
pub use passes::{PASS_DOCUMENTS, PASS_ENTITIES, PASS_FILES, PASS_OPTIONS, Pass, Passes, defaults};

use anyhow::Result;
use projections_extractor_sdk::{Context, extraction, glob, globs, key, relationship};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::process::ExitCode;

/// The built-in's extractor ID.
pub const EXTRACTOR: &str = "renderer-scenarios";

/// The schema of its extraction.
pub const SCHEMA: &str = "graph/v0";

/// The vocabulary its extractions declare, which the `gallery` renderer accepts.
pub const VOCABULARY: &str = "scenarios/v0";

/// The format of the documents it reads.
pub const FORMAT: &str = "projections.scenarios";

/// The format of a saved extraction document, which an extraction file may hold.
pub const SAVED_EXTRACTION: &str = "projections.extraction";

/// The documents read unless `inputs.include` names others.
pub const DEFAULT_INCLUDE: &str = "**/scenarios.json";

/// The kind of each document's entity, and its ID's prefix (`scenarios:<document path>`).
pub const DOCUMENT_KIND: &str = "scenarios";

/// The kind of each scenario's entity, and its ID's prefix (`scenario:<document path>:<scenario id>`).
pub const SCENARIO_KIND: &str = "scenario";

/// The kind of the relationship from a document to each scenario it lists.
pub const CONTAINS: &str = "contains";

/// The kind of every item's evidence.
pub const EVIDENCE_KIND: &str = "projections-scenarios";

/// The comparator a scenario that names no comparator file is compared by.
pub const DEFAULT_COMPARATOR: &str = "default";

/// The renderer name of a custom bundle whose manifest the revision lacks, or names it as no host registers it.
pub const CUSTOM_RENDERER: &str = "custom";

/// A custom bundle's manifest, in its directory.
pub const MANIFEST: &str = "renderer.json";

/// The largest document or extraction file read, in bytes: the bounds the scenarios contract sets
/// (docs/contracts/scenarios.md).
pub const MAX_DOCUMENT_BYTES: usize = 32 * 1024 * 1024;

/// The largest comparator file read, in bytes.
pub const MAX_COMPARATOR_BYTES: usize = 16 * 1024 * 1024;

/// The most scenarios a document lists.
pub const MAX_SCENARIOS: usize = 1000;

/// The longest renderer identifier a scenario names ([`is_renderer_identifier`]).
pub const MAX_RENDERER_IDENTIFIER: usize = 100;

/// The longest name a custom bundle's manifest gives ([`is_renderer_name`]).
pub const MAX_RENDERER_NAME: usize = 64;

/// The fields of a document.
pub const DOCUMENT_FIELDS: &[&str] = &["format", "version", "title", "renderer", "scenarios"];

/// The fields of a scenario.
pub const SCENARIO_FIELDS: &[&str] = &[
    "id",
    "title",
    "group",
    "description",
    "renderer",
    "before",
    "after",
    "extraction",
    "comparator",
    "presentation",
];

/// The fields of a scenario's comparator, when it isn't only a file's path.
pub const COMPARATOR_FIELDS: &[&str] = &["file", "options"];

/// What the definition's inputs ask for: which documents to read.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `inputs.include`, else [`DEFAULT_INCLUDE`]: only matching paths are read.
    pub include: Vec<Regex>,
    /// `inputs.exclude`: matching paths are left out.
    pub exclude: Vec<Regex>,
}

impl Options {
    /// Reads `inputs`, in order `include` and `exclude`; the first that isn't valid is the error.
    pub fn read(inputs: &Value) -> Result<Self> {
        let mut include = globs(inputs.get("include"), "inputs.include")?;
        if include.is_empty() {
            include.push(glob(DEFAULT_INCLUDE)?);
        }
        let exclude = globs(inputs.get("exclude"), "inputs.exclude")?;
        Ok(Options { include, exclude })
    }

    /// Whether `path` is read: it matches an include and no exclude.
    pub fn selects(&self, path: &str) -> bool {
        let matches = |patterns: &[Regex]| patterns.iter().any(|pattern| pattern.is_match(path));
        matches(&self.include) && !matches(&self.exclude)
    }
}

/// The renderer that draws a scenario: a built-in's name, or a custom bundle's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renderer {
    /// The built-in renderer's name, or the custom bundle's manifest name ([`CUSTOM_RENDERER`] without one).
    pub name: String,
    /// A custom bundle's repository-relative directory.
    pub bundle: Option<String>,
}

/// A scenario's before and after, compared.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// The before extraction, normalized by the Engine.
    pub before: Value,
    /// The after extraction, normalized by the Engine.
    pub after: Value,
    /// [`DEFAULT_COMPARATOR`], or the comparator file's repository-relative path.
    pub comparator: String,
    /// The comparison the runner's comparison service made.
    pub comparison: Value,
    /// The Engine's review of the comparison (`{status, reviewable, content, identity, variation}`).
    pub review: Value,
}

/// What a scenario shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// One extraction, normalized by the Engine.
    Extraction(Value),
    /// A before and after, and their comparison.
    Comparison(Comparison),
}

/// One scenario of a document.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    /// Its ID in the document, filename-safe ([`is_scenario_id`]).
    pub id: String,
    /// Its title, its entity's label.
    pub title: String,
    pub renderer: Renderer,
    /// The group it appears under: its own, else its document's title, else its document's path.
    pub group: String,
    pub description: Option<String>,
    /// Its `presentation` object (host and renderer settings), as it is.
    pub presentation: Option<Value>,
    pub content: Content,
    /// More data its entity shows, after what the built-in draws; a pass of a team's own adds to it.
    pub data: Map<String, Value>,
}

impl Scenario {
    /// Its entity's `data`: its renderer (and bundle), group, description, presentation and mode, its extraction or
    /// its before, after, review, comparison and comparator, then [`Scenario::data`].
    pub fn entity_data(&self) -> Value {
        let mut data = Map::new();
        data.insert("renderer".into(), json!(self.renderer.name));
        if let Some(bundle) = &self.renderer.bundle {
            data.insert("bundle".into(), json!(bundle));
        }
        data.insert("group".into(), json!(self.group));
        if let Some(description) = &self.description {
            data.insert("description".into(), json!(description));
        }
        if let Some(presentation) = &self.presentation {
            data.insert("presentation".into(), presentation.clone());
        }
        match &self.content {
            Content::Extraction(extraction) => {
                data.insert("mode".into(), json!("extraction"));
                data.insert("extraction".into(), extraction.clone());
            }
            Content::Comparison(comparison) => {
                data.insert("mode".into(), json!("comparison"));
                data.insert("before".into(), comparison.before.clone());
                data.insert("after".into(), comparison.after.clone());
                data.insert("review".into(), comparison.review.clone());
                data.insert("comparison".into(), comparison.comparison.clone());
                data.insert("comparator".into(), json!(comparison.comparator));
            }
        }
        for (field, value) in &self.data {
            data.insert(field.clone(), value.clone());
        }
        Value::Object(data)
    }
}

/// One `projections.scenarios` document, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Its project-relative path, in its items' IDs and evidence.
    pub path: String,
    /// Its repository-relative path, its entity's `data.path`.
    pub repository_path: String,
    pub title: Option<String>,
    /// The renderer of its scenarios that name none.
    pub renderer: Option<Renderer>,
    /// Its scenarios, in its order.
    pub scenarios: Vec<Scenario>,
    /// More data its entity shows, after what the built-in draws; a pass of a team's own adds to it.
    pub data: Map<String, Value>,
}

impl Document {
    /// Its entity's ID: `scenarios:<path>`.
    pub fn key(&self) -> String {
        key(&[DOCUMENT_KIND, &self.path])
    }

    /// The ID of its scenario `scenario`'s entity: `scenario:<path>:<id>`.
    pub fn scenario_key(&self, scenario: &Scenario) -> String {
        key(&[SCENARIO_KIND, &self.path, &scenario.id])
    }

    /// Its entity's label: its title, else its path.
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.path)
    }

    /// Its entity's `data`: its path, its renderer's name and its scenarios' IDs in order, then [`Document::data`].
    pub fn entity_data(&self) -> Value {
        let mut data = Map::new();
        data.insert("path".into(), json!(self.repository_path));
        if let Some(renderer) = &self.renderer {
            data.insert("renderer".into(), json!(renderer.name));
        }
        let order = self.scenarios.iter().map(|scenario| json!(self.scenario_key(scenario))).collect();
        data.insert("scenarios".into(), Value::Array(order));
        for (field, value) in &self.data {
            data.insert(field.clone(), value.clone());
        }
        Value::Object(data)
    }
}

/// What passes share: the revision they read, the options, the documents selected and read, and the entities,
/// relationships and metadata they draw.
pub struct Catalog<'c> {
    /// The extractor's context: the revision's files, the definition's inputs and the comparison service.
    pub cx: &'c Context,
    /// The definition's inputs, by [`PASS_OPTIONS`].
    pub options: Options,
    /// The project-relative paths of the documents to read, in the revision's order, by [`PASS_FILES`].
    pub files: Vec<String>,
    /// Each document read, in order, by [`PASS_DOCUMENTS`].
    pub documents: Vec<Document>,
    /// The extraction's entities, by [`PASS_ENTITIES`].
    pub entities: Vec<Value>,
    /// The extraction's relationships, by [`PASS_ENTITIES`].
    pub relationships: Vec<Value>,
    /// More metadata of the extraction, after its source, the documents read and its limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Catalog<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Catalog {
            cx,
            options: Options::default(),
            files: vec![],
            documents: vec![],
            entities: vec![],
            relationships: vec![],
            metadata: Map::new(),
        }
    }

    /// [`PASS_OPTIONS`]: reads the definition's inputs.
    pub fn read_options(&mut self) -> Result<()> {
        self.options = Options::read(&self.cx.definition()["inputs"])?;
        Ok(())
    }

    /// [`PASS_FILES`]: the revision's files the options select, in its order.
    pub fn select_files(&mut self) -> Result<()> {
        self.files = self.cx.files()?.iter().filter(|path| self.options.selects(path)).cloned().collect();
        Ok(())
    }

    /// [`PASS_DOCUMENTS`]: reads each file in turn ([`read_document`]), and each `projections.scenarios` document's
    /// scenarios with their extractions and comparisons ([`Source::document`]); a file of another format is left out.
    pub fn read_documents(&mut self) -> Result<()> {
        for path in &self.files {
            let Some(document) = read_document(self.cx, path)? else {
                continue;
            };
            let document = Source { cx: self.cx, path }.document(&document)?;
            self.documents.push(document);
        }
        Ok(())
    }

    /// [`PASS_ENTITIES`]: each document's entity, then its scenarios' entities, each `contains`ed by it. A document or
    /// scenario a pass left out is drawn nowhere.
    pub fn draw(&mut self) -> Result<()> {
        for document in &self.documents {
            let id = document.key();
            let evidence = json!([{"kind": EVIDENCE_KIND, "source": document.path}]);
            self.entities.push(json!({
                "id": id, "kind": DOCUMENT_KIND, "label": document.label(), "data": document.entity_data(),
                "confidence": "authoritative", "evidence": evidence.clone()
            }));
            for scenario in &document.scenarios {
                let scenario_key = document.scenario_key(scenario);
                self.relationships.push(relationship(CONTAINS, &id, &scenario_key));
                self.entities.push(json!({
                    "id": scenario_key, "kind": SCENARIO_KIND, "label": scenario.title, "data": scenario.entity_data(),
                    "confidence": "authoritative", "evidence": evidence.clone()
                }));
            }
        }
        Ok(())
    }

    /// The extraction: the entities and relationships, and metadata naming its source, how many documents it read
    /// and its limitations. The repository is what it describes, so it is always present.
    fn extraction(self) -> Value {
        let mut metadata = json!({
            "source": "projections.scenarios documents and the fixtures they name",
            "documents": self.documents.len(),
            "limitations": ["Custom renderer bundles are named, not run: only built-in renderers draw nested."]
        });
        for (field, value) in self.metadata {
            metadata[field] = value;
        }
        let mut result = extraction(SCHEMA, self.entities, self.relationships, Some(metadata));
        result["vocabularies"] = json!([VOCABULARY]);
        result["presence"] = json!("present");
        result
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut catalog = Catalog::new(cx);
    for pass in &passes.0 {
        pass.run(&mut catalog)?;
    }
    Ok(catalog.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
