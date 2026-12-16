//! The core of the `repository-map` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: the revision's tracked and untracked nonignored files as a directory tree, each file with its size and,
//! when asked, its lines, as `graph/v0`.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Layout`]: [`PASS_OPTIONS`] reads the
//! definition's inputs and entity limit ([`Options`]), [`PASS_FILES`] selects the files to map, each with its size
//! ([`File`]), [`PASS_LINES`] counts each text file's lines when `inputs.lines` asks ([`line_count`]), and
//! [`PASS_TREE`] draws the directories and files, each inside its parent. A team's conventions are passes of its own:
//! one after [`PASS_FILES`] can leave files out, and the directories only they were in aren't drawn; one before
//! [`PASS_TREE`] can add to what each file's entity shows ([`File::data`]). [`main`] runs a composition as an
//! extractor.
//!
//! ```no_run
//! use projections_extractor_repository_layout::{PASS_FILES, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // The team's generators write under `generated/` directories, which aren't worth a place on the map.
//!     let without_generated = Pass::new("without-generated", |layout| {
//!         layout.files.retain(|file| !file.path.split('/').any(|segment| segment == "generated"));
//!         Ok(())
//!     });
//!     projections_extractor_repository_layout::main(defaults().after(PASS_FILES, [without_generated]))
//! }
//! ```

mod passes;

pub use passes::{PASS_FILES, PASS_LINES, PASS_OPTIONS, PASS_TREE, Pass, Passes, defaults};

use anyhow::{Result, bail, ensure};
use projections_extractor_sdk::{Context, basename, extraction, globs, parent, relative_path};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::process::ExitCode;

/// The built-in's extractor ID.
pub const EXTRACTOR: &str = "repository-map";

/// The schema of its extraction.
pub const SCHEMA: &str = "graph/v0";

/// The kind of each directory's entity, and its ID's prefix (`directory:<path>`).
pub const DIRECTORY: &str = "directory";

/// The kind of each file's entity, and its ID's prefix (`file:<path>`), a symlink's too.
pub const FILE: &str = "file";

/// The kind of a symlink's entity.
pub const SYMLINK: &str = "symlink";

/// The kind of each relationship from a directory to what's in it, and its ID's prefix (`contains:<child's ID>`).
pub const CONTAINS: &str = "contains";

/// The path of the root directory.
pub const ROOT: &str = ".";

/// The directory Git keeps its own files in, never mapped wherever it is.
pub const GIT_DIRECTORY: &str = ".git";

/// The entity limit unless the definition's `execution.maxEntities` says otherwise.
pub const DEFAULT_MAX_ENTITIES: usize = 50_000;

/// The most a file is read to count its lines, in bytes.
pub const MAX_LINE_BYTES: usize = 256 * 1024 * 1024;

/// How many of a file's first bytes are read for a NUL, which makes it binary, as Git decides.
pub const SNIFFED_BYTES: usize = 8000;

/// What the definition's inputs ask for: which files to map, whether to count their lines, and the entity limit.
#[derive(Debug, Clone)]
pub struct Options {
    /// `inputs.include`: when any, only matching paths are mapped.
    pub include: Vec<Regex>,
    /// `inputs.exclude`: matching paths aren't mapped.
    pub exclude: Vec<Regex>,
    /// `inputs.lines`: also count the lines of each text file.
    pub lines: bool,
    /// The definition's entity limit, `execution.maxEntities`, else [`DEFAULT_MAX_ENTITIES`].
    pub limit: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            include: vec![],
            exclude: vec![],
            lines: false,
            limit: DEFAULT_MAX_ENTITIES,
        }
    }
}

impl Options {
    /// Reads `definition`'s inputs, in order `include`, `exclude` and `lines` (the first that isn't valid is the error),
    /// and its entity limit.
    pub fn read(definition: &Value) -> Result<Self> {
        let inputs = &definition["inputs"];
        let include = globs(inputs.get("include"), "inputs.include")?;
        let exclude = globs(inputs.get("exclude"), "inputs.exclude")?;
        let lines = match inputs.get("lines") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => bail!("inputs.lines must be a boolean"),
        };
        let limit = definition["execution"]["maxEntities"]
            .as_u64()
            .map_or(DEFAULT_MAX_ENTITIES, |limit| limit as usize);
        Ok(Options {
            include,
            exclude,
            lines,
            limit,
        })
    }

    /// Whether `path` is mapped: it isn't in a [`GIT_DIRECTORY`], matches an include (when there are any) and no
    /// exclude.
    pub fn selects(&self, path: &str) -> bool {
        let included = self.include.is_empty() || self.include.iter().any(|pattern| pattern.is_match(path));
        !in_git_directory(path) && included && !self.exclude.iter().any(|pattern| pattern.is_match(path))
    }
}

/// Whether `path` is in a [`GIT_DIRECTORY`], at any depth.
pub fn in_git_directory(path: &str) -> bool {
    path.split('/').any(|segment| segment == GIT_DIRECTORY)
}

/// Lines in a text file: newline-terminated lines plus a final unterminated one. `None` for binary content (a NUL
/// byte in its first [`SNIFFED_BYTES`], as Git decides).
pub fn line_count(bytes: &[u8]) -> Option<u64> {
    if bytes[..bytes.len().min(SNIFFED_BYTES)].contains(&0) {
        return None;
    }
    let newlines = bytes.iter().filter(|byte| **byte == b'\n').count() as u64;
    Some(newlines + u64::from(bytes.last().is_some_and(|byte| *byte != b'\n')))
}

/// The ID of the directory `path`'s entity ([`ROOT`] for the root).
pub fn directory_id(path: &str) -> String {
    format!("{DIRECTORY}:{path}")
}

/// The ID of the file (or symlink) `path`'s entity.
pub fn file_id(path: &str) -> String {
    format!("{FILE}:{path}")
}

/// A file selected to be mapped: its size, whether it's a symlink, its lines and what more its entity shows.
#[derive(Debug, Clone)]
pub struct File {
    /// Its path, relative to the project.
    pub path: String,
    /// The size of the revision's blob, in bytes; a symlink's is its target path's.
    pub size: u64,
    /// Whether it's a symlink, which is mapped without being followed.
    pub symlink: bool,
    /// Its lines, by [`PASS_LINES`]: `None` unless `inputs.lines` asks, and for a symlink or a binary file.
    pub lines: Option<u64>,
    /// More data its entity shows, beside its path, size and lines; a pass of a team's own adds to it.
    pub data: Map<String, Value>,
}

/// What passes share: the revision they read, the options, the files selected, and the entities, relationships and
/// metadata they draw.
pub struct Layout<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The definition's inputs and entity limit, by [`PASS_OPTIONS`].
    pub options: Options,
    /// The files to map, in the revision's order, by [`PASS_FILES`].
    pub files: Vec<File>,
    /// The extraction's entities, by [`PASS_TREE`].
    pub entities: Vec<Value>,
    /// The extraction's relationships, by [`PASS_TREE`].
    pub relationships: Vec<Value>,
    /// The extraction's metadata, which the built-in writes none of; a pass of a team's own adds to it.
    pub metadata: Map<String, Value>,
    /// The error the revision's files stopped at: a path that leaves the repository (by [`PASS_FILES`]) or a file whose
    /// lines can't be read (by [`PASS_LINES`]). Only the files before it are kept, and [`PASS_TREE`] fails with it once
    /// they are drawn, so an error an earlier file meets, such as the entity limit, is the one the extraction fails
    /// with, as when each file is read and drawn in turn.
    pub stopped: Option<anyhow::Error>,
}

impl<'c> Layout<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Layout {
            cx,
            options: Options::default(),
            files: vec![],
            entities: vec![],
            relationships: vec![],
            metadata: Map::new(),
            stopped: None,
        }
    }

    /// [`PASS_OPTIONS`]: lists the revision's files, so a list that can't be read is the error before any input, then
    /// reads the definition's inputs and entity limit.
    pub fn read_options(&mut self) -> Result<()> {
        self.cx.files()?;
        self.options = Options::read(self.cx.definition())?;
        Ok(())
    }

    /// [`PASS_FILES`]: the revision's files the options select, in its order, each with its size. A file it can't
    /// stat is left out, and the files stop at the first path that leaves the repository ([`Layout::stopped`]).
    pub fn select_files(&mut self) -> Result<()> {
        let cx = self.cx;
        for path in cx.files()? {
            if !self.options.selects(path) {
                continue;
            }
            if let Err(error) = relative_path(path) {
                self.stopped = Some(error);
                break;
            }
            let Ok(entry) = cx.entry(path) else {
                continue;
            };
            self.files.push(File {
                path: path.clone(),
                size: entry.size,
                symlink: entry.symlink,
                lines: None,
                data: Map::new(),
            });
        }
        Ok(())
    }

    /// Fails, as [`PASS_TREE`] would once it drew them, when the files alone are more entities than the limit allows:
    /// each file is one, beside the root. The built-in doesn't call it. A team's pass after [`PASS_FILES`] can, to fail
    /// before any file is read, though then the limit wins over an error a file before it would meet.
    pub fn check_file_limit(&self) -> Result<()> {
        ensure!(self.files.len() < self.options.limit, too_many(self.options.limit));
        Ok(())
    }

    /// [`PASS_LINES`]: when `inputs.lines` asks, counts each file's lines ([`line_count`]), but a symlink's, which isn't
    /// followed. The files stop at the first whose lines can't be read ([`Layout::stopped`]). Reading stops at the
    /// file that takes the map past the entity limit, where [`PASS_TREE`] fails: that file is read, so an error reading
    /// it still comes first, and none after it is. A pass that leaves files out belongs before this one.
    pub fn count_lines(&mut self) -> Result<()> {
        if !self.options.lines {
            return Ok(());
        }
        let mut drawn = BTreeSet::from([ROOT.to_owned()]);
        let mut entities = 1;
        for index in 0..self.files.len() {
            let file = &mut self.files[index];
            entities += new_directories(parent(&file.path), &mut drawn) + 1;
            if !file.symlink {
                match self.cx.read_bytes(&file.path, MAX_LINE_BYTES) {
                    Ok(bytes) => file.lines = line_count(&bytes),
                    Err(error) => {
                        self.files.truncate(index);
                        self.stopped = Some(error);
                        break;
                    }
                }
            }
            if entities > self.options.limit {
                break;
            }
        }
        Ok(())
    }

    /// [`PASS_TREE`]: the root directory, then each file after the directories it's in that aren't drawn yet, each
    /// inside its parent, so only the directories some file is in are drawn. Fails once the entities are more than the
    /// limit, else with the error the files stopped at, if any ([`Layout::stopped`]).
    pub fn draw(&mut self) -> Result<()> {
        self.entities.push(json!({"id":directory_id(ROOT),"kind":DIRECTORY,"label":ROOT}));
        let mut directories = BTreeSet::from([ROOT.to_owned()]);
        for file in &self.files {
            let path = &file.path;
            let p = parent(path);
            add_directory(p, &mut directories, &mut self.entities, &mut self.relationships);
            let mut data = json!({"path":path,"size":file.size});
            if let Some(lines) = file.lines {
                data["lines"] = json!(lines);
            }
            for (field, value) in &file.data {
                data[field] = value.clone();
            }
            let kind = if file.symlink { SYMLINK } else { FILE };
            self.entities.push(json!({"id":file_id(path),"kind":kind,
                "label":basename(path),"data":data,"evidence":[{"kind":"file","source":path}]}));
            self.relationships
                .push(json!({"id":format!("{CONTAINS}:{}", file_id(path)),"from":directory_id(p),"to":file_id(path),"kind":CONTAINS}));
            ensure!(self.entities.len() <= self.options.limit, too_many(self.options.limit));
        }
        self.stopped.take().map_or(Ok(()), Err)
    }

    /// The extraction: the entities and relationships, and the metadata when there's any. The repository is what it
    /// describes, so it is always present.
    fn extraction(self) -> Value {
        let metadata = (!self.metadata.is_empty()).then_some(Value::Object(self.metadata));
        let mut extraction = extraction(SCHEMA, self.entities, self.relationships, metadata);
        extraction["presence"] = json!("present");
        extraction
    }
}

/// How many directories drawing `directory` adds, as [`add_directory`] draws them, marking them in `directories`: it
/// and its parents that aren't drawn yet.
fn new_directories(directory: &str, directories: &mut BTreeSet<String>) -> usize {
    if directories.contains(directory) {
        return 0;
    }
    let added = new_directories(parent(directory), directories);
    directories.insert(directory.to_owned());
    added + 1
}

/// Draws `directory` inside its parent, and its parents before it, unless it's drawn already.
fn add_directory(directory: &str, directories: &mut BTreeSet<String>, entities: &mut Vec<Value>, relationships: &mut Vec<Value>) {
    if directories.contains(directory) {
        return;
    }
    let p = parent(directory);
    add_directory(p, directories, entities, relationships);
    directories.insert(directory.to_owned());
    entities.push(json!({"id":directory_id(directory),"kind":DIRECTORY,"label":basename(directory),"data":{"path":directory}}));
    relationships.push(
        json!({"id":format!("{CONTAINS}:{}", directory_id(directory)),"from":directory_id(p),
        "to":directory_id(directory),"kind":CONTAINS}),
    );
}

/// The failure of a map with more entities than `limit`.
fn too_many(limit: usize) -> String {
    format!(
        "{EXTRACTOR} found more than {limit} files and folders, the projection's entity limit: narrow it with inputs.include or inputs.exclude globs, or raise execution.maxEntities (up to 250000)"
    )
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut layout = Layout::new(cx);
    for pass in &passes.0 {
        pass.run(&mut layout)?;
    }
    // A composition without the tree still fails where the files stopped.
    if let Some(error) = layout.stopped.take() {
        return Err(error);
    }
    Ok(layout.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}

#[cfg(test)]
mod tests {
    use super::line_count;

    #[test]
    fn counts_terminated_and_unterminated_lines_and_skips_binary() {
        assert_eq!(line_count(b""), Some(0));
        assert_eq!(line_count(b"one\ntwo\n"), Some(2));
        assert_eq!(line_count(b"one\ntwo"), Some(2));
        assert_eq!(line_count(b"\n\n"), Some(2));
        assert_eq!(line_count(b"a\0b\n"), None);
    }
}
