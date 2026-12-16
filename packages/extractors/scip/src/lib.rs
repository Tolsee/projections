//! The core of the `scip-file-references` built-in, public so a team composes its own conventions on top of it rather
//! than fork it: cross-file definition references from a SCIP index, produced at each revision by the project's own
//! SCIP indexer or read from an existing index file.
//!
//! The model is SCIP's own, read with the official bindings ([`Index`], [`Document`], [`Occurrence`], [`SymbolRole`]):
//! [`run_indexer`] runs the project's indexer, [`symbol_key`] is a symbol's identity without its package version, and
//! [`document_root`] finds the directory a committed index's paths are relative to.
//!
//! The built-in is [`defaults`], a composition of named passes over a [`Database`]: [`PASS_INDEX`] reads or produces
//! the index, [`PASS_DOCUMENTS`] keeps the documents the revision has, [`PASS_DEFINITIONS`] finds where each symbol is
//! defined, [`PASS_REFERENCES`] connects each file to the files whose definitions it refers to, and [`PASS_GRAPH`]
//! draws the files and their connections. A team's conventions are passes of its own: one after [`PASS_DOCUMENTS`] can
//! leave out its generated files; one after [`PASS_GRAPH`] can group the files into its components. [`main`] runs a
//! composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_scip::{PASS_DOCUMENTS, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // Files under `__generated__/` are the team's codegen output, not code anyone reviews.
//!     let generated = Pass::new("generated", |database| {
//!         database.documents.retain(|file, _| !file.contains("/__generated__/"));
//!         Ok(())
//!     });
//!     projections_extractor_scip::main(defaults().after(PASS_DOCUMENTS, [generated]))
//! }
//! ```

mod constants;
mod passes;

pub use constants::{DOCUMENT_SAMPLE, MAX_EVIDENCE, MAX_INDEX_BYTES, MAX_SYMBOLS};
pub use passes::{PASS_DEFINITIONS, PASS_DOCUMENTS, PASS_GRAPH, PASS_INDEX, PASS_REFERENCES, Pass, Passes, defaults};
pub use scip::types::{Document, Index, Occurrence, SymbolRole};

use anyhow::{Context as _, Result, bail, ensure};
use projections_extractor_sdk::{Context, Scratch, execute, extraction, input, path, percent, read_file, repository_path, strings};
use protobuf::Message;
use scip::symbol::{SymbolFormatOptions, format_symbol_with, is_local_symbol, parse_symbol};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "scip-file-references";

/// The schema every extraction has.
pub const SCHEMA: &str = "graph/v0";

/// The argv token replaced with a private index path outside the revision.
pub const OUTPUT: &str = "{output}";
/// Where SCIP indexers write when not told otherwise.
pub const DEFAULT_INDEX: &str = "index.scip";

/// What the extraction always leaves out, listed in `metadata.limitations`.
pub const LIMITATIONS: [&str; 2] = [
    "Only cross-file references to definitions in indexed repository files are modeled; source positions are evidence, not identity.",
    "Symbols are SCIP symbol strings without their package version; each relationship lists at most 50, in sorted order, and counts all of them in symbolCount.",
];

/// Of `candidates` (directories, `""` for the root), the first that a committed index's document paths are relative
/// to: every one of its first documents that `listed` would hold, joined to it, is among `files`. `None` when the
/// index isn't valid, has no such documents, or no candidate holds them.
pub fn document_root<'a>(bytes: &[u8], candidates: &[&'a str], files: &BTreeSet<&str>, listed: impl Fn(&str) -> bool) -> Option<&'a str> {
    let index = Index::parse_from_bytes(bytes).ok()?;
    let documents: Vec<String> = index
        .documents
        .iter()
        .filter_map(|document| repository_path(&document.relative_path).ok())
        .filter(|relative| !relative.is_empty())
        .take(DOCUMENT_SAMPLE)
        .collect();
    let join = |prefix: &str, relative: &str| {
        if prefix.is_empty() {
            relative.to_owned()
        } else {
            format!("{prefix}/{relative}")
        }
    };
    candidates.iter().copied().find(|prefix| {
        let shown: Vec<String> = documents
            .iter()
            .map(|relative| join(prefix, relative))
            .filter(|file| listed(file))
            .collect();
        !shown.is_empty() && shown.iter().all(|file| files.contains(file.as_str()))
    })
}

/// Runs the configured indexer (`inputs.indexer`) in the revision, in the repository-relative directory `prefix`, with
/// the checkout's installed packages linked in, and returns the index it wrote. It needs trust.
pub fn run_indexer(root: &Path, files: &[String], prefix: &str, definition: &Value, cx: &Context) -> Result<Vec<u8>> {
    let argv = strings(&definition["inputs"]["indexer"], "inputs.indexer")?;
    ensure!(!argv.is_empty(), "inputs.indexer must be a nonempty argv");
    let directory = if prefix.is_empty() {
        root.to_path_buf()
    } else {
        path(root, prefix, false, false)?
    };
    ensure!(directory.is_dir(), "inputs.root must be a directory in the revision: {prefix}");
    let scratch;
    let (argv, output): (Vec<String>, PathBuf) = if argv.iter().any(|a| a.contains(OUTPUT)) {
        scratch = Scratch::temporary("scip")?;
        let output = scratch.0.join(DEFAULT_INDEX);
        let text = output.to_str().context("Temporary index path is not UTF-8")?;
        (argv.iter().map(|a| a.replace(OUTPUT, text)).collect(), output)
    } else {
        let output = directory.join(DEFAULT_INDEX);
        ensure!(
            fs::symlink_metadata(&output).is_err(),
            "The revision already contains {DEFAULT_INDEX} where the indexer writes; read it with inputs.index or pass {OUTPUT} in inputs.indexer"
        );
        (argv, output)
    };
    cx.require_trust()?;
    let links = Links::new(root, &cx.checkout()?, files)?;
    let ran = execute(cx, &directory, argv, None, BTreeMap::new(), true);
    drop(links);
    ran?;
    let bytes =
        read_file(&output, MAX_INDEX_BYTES).with_context(|| format!("The SCIP indexer did not write an index to {}", output.display()));
    if output.starts_with(&directory) {
        let _ = fs::remove_file(&output);
    }
    bytes
}

/// The checkout's installed `node_modules` directories, linked into a
/// materialized revision while its indexer runs and removed afterward.
///
/// Revisions are materialized without ignored files, so the packages the project
/// installed exist only in the repository checkout. Linking them at the same
/// relative paths lets an indexer resolve external types as it would in the
/// checkout, as the Node helper resolves the project's own packages there.
struct Links(Vec<PathBuf>);

impl Links {
    fn new(root: &Path, checkout: &Path, files: &[String]) -> Result<Self> {
        let mut links = Self(vec![]);
        let checkout = projections_extractor_sdk::canonical(checkout).context("Cannot resolve the repository checkout")?;
        if checkout == root {
            return Ok(links);
        }
        let mut directories = BTreeSet::from([String::new()]);
        for file in files {
            let mut parent = file.as_str();
            while let Some((directory, _)) = parent.rsplit_once('/') {
                if !directories.insert(directory.to_owned()) {
                    break;
                }
                parent = directory;
            }
        }
        for directory in directories {
            if directory.split('/').any(|segment| segment == "node_modules") {
                continue;
            }
            let installed = checkout.join(&directory).join("node_modules");
            let link = root.join(&directory).join("node_modules");
            if !fs::metadata(&installed).is_ok_and(|m| m.is_dir())
                || fs::symlink_metadata(&link).is_ok()
                || !fs::symlink_metadata(root.join(&directory)).is_ok_and(|m| m.is_dir())
            {
                continue;
            }
            symlink(&installed, &link).with_context(|| format!("Cannot link installed packages at {}", link.display()))?;
            links.0.push(link);
        }
        Ok(links)
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        for link in &self.0 {
            let _ = fs::remove_file(link).or_else(|_| fs::remove_dir(link));
        }
    }
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

/// A symbol's identity without its package version, so a version bump alone
/// doesn't change which symbols a file refers to.
pub fn symbol_key(symbol: &str) -> String {
    match parse_symbol(symbol) {
        Ok(parsed) => format_symbol_with(
            parsed,
            SymbolFormatOptions {
                include_scheme: true,
                include_package_manager: true,
                include_package_name: true,
                include_package_version: false,
                include_descriptor: true,
            },
        ),
        Err(_) => symbol.to_owned(),
    }
}

/// The references from one file to the definitions in another.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Connection {
    /// Each reference: its line, its column and its symbol.
    pub references: BTreeSet<(i32, i32, String)>,
    /// The symbols referred to, by [`symbol_key`].
    pub symbols: BTreeSet<String>,
    /// The first [`MAX_EVIDENCE`] references' locations, as evidence.
    pub evidence: Vec<Value>,
}

/// A file's entity ID.
pub fn file_id(file: &str) -> String {
    format!("file:{}", percent(file))
}

/// The ID of the `references` relationship from the file `from` to the file `to`.
pub fn reference_id(from: &str, to: &str) -> String {
    format!("references:{}:{}", percent(from), percent(to))
}

/// What passes share: the revision they read, the index and its documents, where each symbol is defined, the
/// connections between files, and the entities, relationships and metadata they draw.
pub struct Database<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// `inputs.root`, repository-relative (empty for the root): where the indexer runs and the documents' paths start.
    pub prefix: String,
    /// The index, by [`PASS_INDEX`]; [`PASS_DOCUMENTS`] takes its documents.
    pub index: Index,
    /// Where the index came from, the extraction's `metadata.index`: its path, or `indexer`.
    pub source: String,
    /// Whether an indexer produced the index at this revision, so its documents may name files the revision doesn't
    /// have (generated or ignored), rather than being stale.
    pub generated: bool,
    /// Whether the index is present at the revision, by [`PASS_INDEX`]: `false` when the declared index or root isn't.
    pub present: bool,
    /// Each document's occurrences, by its repository-relative file, by [`PASS_DOCUMENTS`].
    pub documents: BTreeMap<String, Vec<Occurrence>>,
    /// The documents of files the revision doesn't have, left out, by [`PASS_DOCUMENTS`].
    pub excluded: BTreeSet<String>,
    /// The files that define each symbol, by [`PASS_DEFINITIONS`].
    pub definitions: BTreeMap<String, BTreeSet<String>>,
    /// The connections between files, by (from, to), by [`PASS_REFERENCES`].
    pub connections: BTreeMap<(String, String), Connection>,
    /// How many references name symbols no indexed file defines, by [`PASS_REFERENCES`].
    pub external_references: u64,
    /// The extraction's entities and relationships, by [`PASS_GRAPH`].
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// More metadata of the extraction, beside its source, index, tool, references, excluded documents and limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Database<'c> {
    /// What passes start from for the revision `cx` examines. An `inputs.root` outside the repository fails.
    pub fn new(cx: &'c Context) -> Result<Self> {
        let prefix = repository_path(input(cx.definition(), "root", Some("."))?)?;
        Ok(Database {
            cx,
            prefix,
            index: Index::default(),
            source: String::new(),
            generated: false,
            present: true,
            documents: BTreeMap::new(),
            excluded: BTreeSet::new(),
            definitions: BTreeMap::new(),
            connections: BTreeMap::new(),
            external_references: 0,
            entities: vec![],
            relationships: vec![],
            metadata: Map::new(),
        })
    }

    /// The index pass: the index `inputs.index` names, or the one `inputs.indexer` writes (with trust). Exactly one of
    /// them must be set.
    pub fn read_index(&mut self) -> Result<()> {
        let (cx, root, files, definition) = (self.cx, self.cx.root(), self.cx.files()?, self.cx.definition());
        let inputs = &definition["inputs"];
        let has = |name: &str| inputs.get(name).is_some_and(|v| !v.is_null());
        let bytes = match (has("indexer"), has("index")) {
            (true, true) => bail!("Set inputs.indexer or inputs.index, not both"),
            (false, false) => bail!(
                "Set inputs.indexer to the project's SCIP indexer (for example [\"scip-typescript\",\"index\",\"--output\",\"{{output}}\"]) or inputs.index to an existing index"
            ),
            (false, true) => {
                let index = input(definition, "index", None)?;
                self.source = index.to_owned();
                // A revision without the declared index (before it was added) references nothing.
                if !cx.subject_exists(index)? {
                    self.present = false;
                    return Ok(());
                }
                read_file(&path(root, index, false, false)?, MAX_INDEX_BYTES)?
            }
            (true, false) => {
                (self.source, self.generated) = ("indexer".into(), true);
                if !self.prefix.is_empty() && !cx.subject_exists(&self.prefix)? {
                    self.present = false;
                    return Ok(());
                }
                run_indexer(root, files, &self.prefix, definition, cx)?
            }
        };
        self.index = Index::parse_from_bytes(&bytes).context("Invalid SCIP index")?;
        Ok(())
    }

    /// The documents pass: each document's occurrences, by the file it is of. A committed index naming a file the
    /// revision doesn't have is stale and fails; an indexer's is left out.
    pub fn read_documents(&mut self) -> Result<()> {
        let files: BTreeSet<_> = self.cx.files()?.iter().map(String::as_str).collect();
        for document in std::mem::take(&mut self.index.documents) {
            let relative =
                repository_path(&document.relative_path).with_context(|| format!("SCIP document path {:?}", document.relative_path))?;
            ensure!(!relative.is_empty(), "SCIP document has an empty path");
            let file = if self.prefix.is_empty() {
                relative
            } else {
                format!("{}/{relative}", self.prefix)
            };
            if !files.contains(file.as_str()) {
                // A fresh index of this revision can include generated or ignored
                // files; a supplied index naming a missing file is stale.
                ensure!(
                    self.generated,
                    "SCIP document {file} is absent from the revision; regenerate the index for this revision"
                );
                self.excluded.insert(file);
                continue;
            }
            self.documents.entry(file).or_default().extend(document.occurrences);
        }
        Ok(())
    }

    /// The definitions pass: the files that define each symbol that isn't local.
    pub fn find_definitions(&mut self) -> Result<()> {
        for (file, occurrences) in &self.documents {
            for occurrence in occurrences {
                if occurrence.symbol_roles & SymbolRole::Definition as i32 != 0
                    && !occurrence.symbol.is_empty()
                    && !is_local_symbol(&occurrence.symbol)
                {
                    self.definitions.entry(occurrence.symbol.clone()).or_default().insert(file.clone());
                }
            }
        }
        Ok(())
    }

    /// The references pass: each file's references to the definitions in other files, and how many name symbols no
    /// indexed file defines.
    pub fn find_references(&mut self) -> Result<()> {
        let definition_roles = SymbolRole::Definition as i32 | SymbolRole::ForwardDefinition as i32;
        for (from, occurrences) in &self.documents {
            for occurrence in occurrences {
                if occurrence.symbol_roles & definition_roles != 0 || occurrence.symbol.is_empty() || is_local_symbol(&occurrence.symbol) {
                    continue;
                }
                let range = &occurrence.range;
                ensure!(
                    matches!(range.len(), 3 | 4) && range.iter().all(|n| *n >= 0),
                    "SCIP occurrence in {from} has an invalid range {range:?}"
                );
                let Some(targets) = self.definitions.get(&occurrence.symbol) else {
                    self.external_references += 1;
                    continue;
                };
                for to in targets.iter().filter(|to| *to != from) {
                    let connection = self.connections.entry((from.clone(), to.clone())).or_default();
                    let reference = (range[0], range[1], occurrence.symbol.clone());
                    if connection.references.insert(reference) {
                        connection.symbols.insert(symbol_key(&occurrence.symbol));
                        if connection.evidence.len() < MAX_EVIDENCE {
                            connection.evidence.push(json!({"kind":"scip-reference","source":from,
                                "location":{"line":range[0]+1,"column":range[1]+1}}));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The graph pass: each connected file, and its references to each other file.
    pub fn draw(&mut self) -> Result<()> {
        let participating: BTreeSet<&String> = self.connections.keys().flat_map(|(a, b)| [a, b]).collect();
        self.entities.extend(participating.into_iter().map(|file| {
            json!({"id":file_id(file),"kind":"file","label":file,
                "confidence":"derived","evidence":[{"kind":"scip-document","source":file}]})
        }));
        self.relationships.extend(self.connections.iter().map(|((from, to), c)| {
            json!({
                "id":reference_id(from, to),"kind":"references",
                "from":file_id(from),"to":file_id(to),
                "data":{"references":c.references.len(),"symbolCount":c.symbols.len(),
                    "symbols":c.symbols.iter().take(MAX_SYMBOLS).collect::<Vec<_>>()},
                "confidence":"derived","evidence":c.evidence,
            })
        }));
        Ok(())
    }

    /// The extraction: the entities, the relationships and the metadata.
    fn extraction(self) -> Value {
        let tool = self
            .index
            .metadata
            .tool_info
            .as_ref()
            .map(|tool| json!({"name":tool.name,"version":tool.version}));
        let mut metadata = json!({
            "source":"SCIP definition and reference occurrences","index":self.source,"tool":tool,
            "externalReferences":self.external_references,"excludedDocuments":self.excluded.len(),
            "limitations":LIMITATIONS,
        });
        if let Some(metadata) = metadata.as_object_mut() {
            metadata.extend(self.metadata);
        }
        let mut extraction = extraction(SCHEMA, self.entities, self.relationships, Some(metadata));
        if self.present {
            // Present: an indexer run at the repository's root checks no anchor.
            extraction["presence"] = json!("present");
        }
        extraction
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut database = Database::new(cx)?;
    for pass in &passes.0 {
        pass.run(&mut database)?;
    }
    Ok(database.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
