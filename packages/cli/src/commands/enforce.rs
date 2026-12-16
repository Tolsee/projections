//! `projections enforce`: structural verification of one revision. Each
//! selected projection is extracted, and its rules (`<id>/rules.yaml`, read
//! from the same revision) are enforced against the extraction.

use super::{Execution, Format, install_cancellation, present, reported, write_sarif};
use crate::{colour::Paint, help_text, runtime, verification, verification::sarif};
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{io::Write, path::Path, path::PathBuf};

#[derive(Args)]
#[command(
    long_about = help_text::from_markdown(include_str!("help/enforce.long-about.md")),
    after_help = help_text::from_markdown(include_str!("help/enforce.after-help.md"))
)]
pub struct Enforce {
    /// Revision to extract and judge: a commit, branch, tag or working-tree [default: working-tree]
    pub revision: Option<String>,
    /// The projections whose rules to enforce [default: every one the revision defines with a rules file]
    #[arg(short = 'p', long = "projection", value_name = "ID")]
    pub projections: Vec<String>,
    /// Judge this saved extraction (as show --output writes it, unedited), as the revision it records with its rules, or extractor output (what the extractor writes to stdout), with which no exception is found stale or loose, for the one projection instead of extracting. Any other file is an input error (exit status 2)
    #[arg(long, value_name = "FILE", conflicts_with = "revision")]
    pub from: Option<PathBuf>,
    /// Fail on an inconclusive rule, rather than warn
    #[arg(long)]
    pub strict: bool,
    /// Rewrite the working tree's rules files from this evaluation: remove stale exceptions, move renamed ones with their reasons, lower loose budgets and record the extractor's identity version
    #[arg(long, conflicts_with_all = ["revision", "from"])]
    pub record: bool,
    /// With --record, also add an exact exception, with an empty reason to write, for each violation no entry matches
    #[arg(long, requires = "record")]
    pub add: bool,
    /// Also write the result to a new FILE as SARIF 2.1.0, for GitHub code scanning and other SARIF viewers: each unexcepted violation at the code its evidence cites
    #[arg(long, value_name = "FILE")]
    pub sarif: Option<PathBuf>,
    #[command(flatten)]
    pub format: Format,
    #[command(flatten)]
    pub execution: Execution,
}

pub async fn enforce(directory: &Path, args: Enforce) -> Result<()> {
    let runner = args.execution.runner(directory)?;
    install_cancellation(&runner)?;
    let reference = args.revision.as_deref().unwrap_or("working-tree");
    for id in &args.projections {
        runner.require_definition_file_valid(id)?;
    }
    let mut projections = runner.rules_selected(reference, args.projections)?;
    ensure!(
        args.from.is_none() || projections.len() == 1,
        "--from judges one projection's extraction: select it with -p"
    );
    // A file it can't use fails the command as an input error before anything is judged, never as a projection's
    // failed enforcement.
    let supplied = match (&args.from, projections.first()) {
        (Some(file), Some((id, _))) => Some(runner.extraction_input(file, Some(id), runtime::Accepted::JUDGED)?),
        _ => None,
    };
    // A saved extraction is judged by the rules of the commit it records, as enforcing that commit would judge it.
    if let Some(commit) = supplied.as_ref().and_then(saved_commit) {
        let id = projections.remove(0).0;
        projections = runner.rules_selected(commit, vec![id]).with_context(|| {
            format!("Read the rules of commit {commit}, which the saved extraction records: fetch it, or judge the extraction field on its own as extractor output")
        })?;
    }
    let options = runtime::Verify {
        strict: args.strict,
        recording: args.record,
    };
    let mut documents = Vec::new();
    // The rules text each verification enforced; none for a projection that failed.
    let mut enforced = Vec::new();
    let mut recorded = Vec::new();
    for (id, source) in &projections {
        let verified = (|| -> Result<(Value, String)> {
            let source = source.as_ref().map_err(|error| anyhow::anyhow!("{error:#}"))?;
            let document = match &supplied {
                Some(document) => document.clone(),
                None => runner.show(id, reference, None)?,
            };
            let (mut verification, text) = if args.record {
                let (line, text) = record_file(&runner, source, &document, args.add)?;
                recorded.push(line);
                // What the rewritten file says of the same extraction.
                let rewritten = runtime::RulesSource { text, ..source.clone() };
                (runtime::verify(id, &rewritten, &document, options)?, rewritten.text)
            } else {
                (runtime::verify(id, source, &document, options)?, source.text.clone())
            };
            runner.locate(&document, &mut verification)?;
            Ok((verification, text))
        })();
        match verified {
            Ok((verification, text)) => {
                documents.push(verification);
                enforced.push(Some(text));
            }
            Err(error) => {
                runner.check_cancelled()?;
                let path = match source {
                    Ok(source) => source.path.as_str(),
                    Err(unreadable) => runtime::UnreadableRules::path(unreadable).unwrap_or_default(),
                };
                documents
                    .push(json!({"projection": id, "rules": {"path": path}, "enforcement": "fail", "error": runtime::diagnostic(&error)}));
                enforced.push(None);
            }
        }
    }
    if let Some(path) = &args.sarif {
        write_sarif(path, &sarif_projections(&documents, &enforced))?;
    }
    let levels: Vec<&str> = documents
        .iter()
        .map(|document| document["enforcement"].as_str().unwrap_or("fail"))
        .collect();
    let enforcement = verification::overall(&levels);
    let report = json!({"format": "projections.enforce", "version": 0, "enforcement": enforcement, "projections": documents});
    let text = || {
        let mut text = verification::painted_enforce(&report, Paint::stdout());
        if projections.is_empty() {
            text = format!("No projection at {reference} has a rules file (.github/projections/<id>/rules.yaml).\n");
        }
        for line in &recorded {
            text.push_str(line);
        }
        text
    };
    if args.format.json || args.format.output.is_some() {
        present(&report, &args.format, String::new, &[])?;
        for line in &recorded {
            eprint!("{line}");
        }
    } else {
        std::io::stdout().lock().write_all(text().as_bytes())?;
    }
    reported(enforcement != "fail", || {
        "structural verification failed: a required rule has an unexcepted violation, a rule errs, or an exception is stale or loose".into()
    })
}

/// The commit a saved extraction (made by running its extractor, not supplied as extractor output) records.
fn saved_commit(document: &Value) -> Option<&str> {
    let revision = &document["provenance"]["revision"];
    if !runtime::canonical_inputs(document) || revision["kind"] != "commit" {
        return None;
    }
    revision["commit"].as_str()
}

/// Rewrites one rules file in the working tree from its extraction.
fn record_file(runner: &runtime::Runner, source: &runtime::RulesSource, document: &Value, add: bool) -> Result<(String, String)> {
    let recording = runtime::record(source, document, add)?;
    let text = recording["text"].as_str().context("The recording has no text")?.to_owned();
    let path = runner.repository_root()?.join(&source.path);
    if text != source.text {
        std::fs::write(&path, &text).with_context(|| format!("Write {}", path.display()))?;
    }
    let count = |key: &str| recording[key].as_u64().unwrap_or_default();
    let mut line = format!(
        "Recorded {}: {} removed, {} moved, {} lowered, {} added.\n",
        source.path,
        count("removed"),
        count("moved"),
        count("lowered"),
        count("added")
    );
    if count("added") > 0 {
        line.push_str("  Write a reason for each added exception: the file doesn't load until every one has one.\n");
    }
    for undecided in recording["undecided"].as_array().into_iter().flatten() {
        let text = |key: &str| undecided[key].as_str().unwrap_or_default();
        line.push_str(&format!(
            "  {}: {} An entry matches it but doesn't accept it: {} ({}). Decide by hand.\n",
            text("rule"),
            text("message"),
            text("exception"),
            text("why")
        ));
    }
    Ok((line, text))
}

/// Each projection's part of the SARIF log: its verification and the rules
/// text it enforced, or why its rules couldn't be enforced.
fn sarif_projections<'a>(documents: &'a [Value], enforced: &'a [Option<String>]) -> Vec<sarif::Projection<'a>> {
    documents
        .iter()
        .zip(enforced)
        .map(|(document, text)| match text {
            Some(rules) => sarif::Projection::Verified {
                verification: document,
                rules,
            },
            None => {
                let text = |pointer: &str| document.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_owned();
                sarif::Projection::Unenforceable {
                    projection: text("/projection"),
                    path: text("/rules/path"),
                    message: text("/error/message"),
                }
            }
        })
        .collect()
}

/// A batch's structural verification, for SARIF: each projection's
/// verification with the rules file it read, or why its rules weren't
/// enforced (they couldn't be, or it wasn't extracted).
pub(super) fn batch_sarif<'a>(
    batch: &'a Value,
    rules: &'a std::collections::BTreeMap<String, runtime::FoundRules>,
) -> Vec<sarif::Projection<'a>> {
    let mut projections = Vec::new();
    for item in batch["results"].as_array().into_iter().flatten() {
        let id = item["id"].as_str().unwrap_or_default();
        let found = rules.get(id);
        if let (Some(verification), Some(source)) = (item.get("verification"), found.and_then(|found| found.source.as_ref())) {
            projections.push(sarif::Projection::Verified {
                verification,
                rules: &source.text,
            });
            continue;
        }
        let message = match (item["verificationDiagnostics"][0]["message"].as_str(), found) {
            (Some(message), _) => message.to_owned(),
            (None, Some(_)) if item["status"] == "error" => {
                let reason = item["diagnostics"][0]["message"].as_str().unwrap_or("it failed");
                format!("the projection couldn't be extracted: {reason}")
            }
            _ => continue,
        };
        // Where its rules are; a failure no rules file is known for goes where one would be.
        let path = found.map_or_else(|| runtime::rules_paths(id).swap_remove(0), |found| found.path.clone());
        projections.push(sarif::Projection::Unenforceable {
            projection: id.to_owned(),
            path,
            message,
        });
    }
    projections
}
