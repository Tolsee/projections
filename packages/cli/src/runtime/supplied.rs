//! Files a command reads in place of extracting (`show --from`, `check --from`,
//! `enforce --from`, `compare --before-extraction` and `--after-extraction`),
//! read by one loader: a saved `projections.extraction` document, as
//! `projections show --output` writes it, or extractor output, what an extractor
//! writes to stdout. A file that is neither, or a saved document that isn't what
//! was saved or is another projection's, is an [`InvalidInput`]: a mistake in
//! what the command was given, never a result of the projection.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

use super::Runner;
use crate::{artifact, engine};

/// The exit status of a command whose input file it can't use, as for an invalid
/// command line (docs/runner/commands.md#errors), so it is never mistaken for a
/// failed check or rule.
pub const INVALID_INPUT_STATUS: u8 = 2;

/// What a command takes from a file in place of extracting.
#[derive(Clone, Copy)]
pub struct Accepted {
    /// Whether a saved `projections.comparison` document is taken too (`show --from`).
    pub comparison: bool,
    /// What a saved extraction whose extraction was changed after it was saved is.
    pub edited: Edited,
}

/// What a saved extraction whose digest no longer matches its extraction (edited by hand) is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edited {
    /// With the projection named, its extraction is taken as extractor output, made a document again by the working
    /// tree's definition: to present or compare a hand-made extraction.
    Remade,
    /// An input error: a judgement of the extraction must be of the document as it was saved.
    Rejected,
}

/// A file a command was given to read instead of extracting that it can't use: what the file is, what the command
/// takes, and why this file isn't that.
#[derive(Debug)]
pub struct InvalidInput {
    path: String,
    expected: &'static str,
    /// Whether the file was read as extractor output, which the Engine then rejected.
    extractor_output: bool,
    reason: anyhow::Error,
}

impl InvalidInput {
    fn error(path: &Path, accepted: Accepted, extractor_output: bool, reason: anyhow::Error) -> anyhow::Error {
        anyhow::Error::new(Self {
            path: path.display().to_string(),
            expected: accepted.expected(),
            extractor_output,
            reason,
        })
    }

    /// Whether the Engine rejected the file as extractor output, so its diagnostics point into the extraction.
    pub fn is_extractor_output(&self) -> bool {
        self.extractor_output
    }
}

impl std::fmt::Display for InvalidInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} isn't an input this command takes ({})", self.path, self.expected)
    }
}

impl std::error::Error for InvalidInput {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.reason.as_ref())
    }
}

impl Accepted {
    /// What `enforce --from` takes: a judgement is of a saved extraction as it was saved.
    pub const JUDGED: Self = Self {
        comparison: false,
        edited: Edited::Rejected,
    };
    /// What `compare --before-extraction` and `--after-extraction` and `check --from` take.
    pub const EXTRACTION: Self = Self {
        comparison: false,
        edited: Edited::Remade,
    };
    /// What `show --from` takes.
    pub const PRESENTED: Self = Self {
        comparison: true,
        edited: Edited::Remade,
    };

    fn expected(self) -> &'static str {
        if self.comparison {
            "a projections.extraction or projections.comparison document, as projections show --output and compare --output write them, or extractor output, what an extractor writes to stdout"
        } else {
            "a projections.extraction document, as projections show --output writes it, or extractor output, what an extractor writes to stdout"
        }
    }
}

impl Runner {
    /// The document a command reads from `path` instead of extracting: a saved document, its digest and (with `id`,
    /// the projection named) its projection checked, as it is; or, as the working tree's definition of `id` makes it,
    /// extractor output. Any file it can't use is an [`InvalidInput`]; a definition it can't read is not.
    pub fn extraction_input(&self, path: &Path, id: Option<&str>, accepted: Accepted) -> Result<Value> {
        let invalid = |reason: anyhow::Error| InvalidInput::error(path, accepted, false, reason);
        // A saved document's ceiling, above the most any extractor may write to stdout, which reading it as one checks.
        let bytes = artifact::read_artifact(path, artifact::MAX_DOCUMENT_BYTES).map_err(invalid)?;
        let written = bytes.len() as u64;
        let text = String::from_utf8(bytes).map_err(|_| invalid(anyhow!("it is not UTF-8 text")))?;
        let value = artifact::parse(&text).map_err(|error| invalid(error.context("it is not JSON")))?;
        if !value.is_object() {
            return Err(invalid(anyhow!("it is JSON, but not an object")));
        }
        let document = match value.get("format") {
            Some(format) if format == "projections.extraction" => {
                return self.saved_extraction(&value, written, id, accepted, path);
            }
            Some(format) if format == "projections.comparison" && accepted.comparison => {
                artifact::validate_comparison(&value).map_err(invalid)?
            }
            Some(format) => {
                let format = format.as_str().unwrap_or("not a string");
                return Err(invalid(anyhow!("its format, {format}, is none of those")));
            }
            None if value.get("protocolVersion").is_none() => {
                return Err(invalid(anyhow!(
                    "it has neither the format a saved document names nor the protocolVersion extractor output starts with"
                )));
            }
            None => {
                let Some(id) = id else {
                    return Err(invalid(anyhow!(
                        "it is extractor output, not a saved document: name its projection with -p ID, whose working-tree definition then applies to it"
                    )));
                };
                return self.supplied_output(id, &text, written, path, accepted);
            }
        };
        same_projection(&document, id).map_err(invalid)?;
        Ok(document)
    }

    /// A saved extraction document, validated with its digest, as it is; or, edited by hand and with `id` named and
    /// the edit [`Edited::Remade`], its extraction as extractor output of `id`.
    fn saved_extraction(&self, value: &Value, written: u64, id: Option<&str>, accepted: Accepted, path: &Path) -> Result<Value> {
        let invalid = |reason: anyhow::Error| InvalidInput::error(path, accepted, false, reason);
        if written > artifact::MAX_ARTIFACT_BYTES as u64 {
            return Err(invalid(anyhow!("Extraction artifact exceeds byte limit")));
        }
        let error = match artifact::validate_extraction(value) {
            Ok(document) => {
                same_projection(&document, id).map_err(invalid)?;
                return Ok(document);
            }
            Err(error) => error,
        };
        let edited = format!("{error:#}").contains("Extraction digest mismatch");
        match (edited, id, accepted.edited) {
            (true, Some(id), Edited::Remade) => {
                same_projection(value, Some(id)).map_err(invalid)?;
                let mut extraction = value["extraction"].clone();
                extraction["protocolVersion"] = json!(0);
                let extraction = engine("decode", json!({"json": serde_json::to_string(&extraction)?})).map_err(invalid)?;
                self.supplied_documents(id, vec![(extraction, path.to_path_buf())])?
                    .remove(0)
                    .map_err(invalid)
            }
            (true, _, Edited::Rejected) => Err(invalid(anyhow!(
                "Extraction digest mismatch: its extraction was changed after it was saved, and a judgement is of the document as it was saved. To judge a hand-made extraction, pass it as extractor output: the document's extraction field on its own"
            ))),
            _ => Err(invalid(error)),
        }
    }

    /// The extraction document the working tree's definition of `id` makes of extractor output `text`.
    fn supplied_output(&self, id: &str, text: &str, written: u64, path: &Path, accepted: Accepted) -> Result<Value> {
        let rejected = |reason: anyhow::Error| InvalidInput::error(path, accepted, true, reason);
        // As an extractor's output is read when it runs: the warnings beside it go among the limitations.
        let (extraction, warnings) = super::extractor_output::read(text).map_err(rejected)?;
        let mut document = self
            .supplied_within(id, vec![(extraction, path.to_path_buf(), Some(written))])?
            .remove(0)
            .map_err(rejected)?;
        super::limits::record_warnings(&mut document, &warnings);
        Ok(document)
    }
}

/// Fails unless the saved document is of projection `id`, when one is named: an extraction's own projection, or a
/// comparison's, which its validation already holds the same on both sides.
fn same_projection(document: &Value, id: Option<&str>) -> Result<()> {
    let Some(id) = id else {
        return Ok(());
    };
    let projection = match document["format"].as_str() {
        Some("projections.comparison") => &document["before"]["projection"],
        _ => &document["projection"],
    };
    let saved = projection["id"].as_str().context("it names no projection")?;
    if saved == id {
        return Ok(());
    }
    Err(anyhow!(
        "it is projection {saved}'s, not {id}'s: name the projection it is of with -p {saved}, or pass {id}'s"
    ))
}
