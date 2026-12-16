//! `show` and `compare`: a revision or a change through a projection,
//! as text, JSON, a PNG or an HTML page (see `image`).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use anyhow::{Context, Result, bail};
use clap::Args;
use serde_json::Value;

use super::image::{Drawn, Png, draw, draw_with, ready_to_draw, renderer_revision};
use super::{Definition, Execution, batch_failed, install_cancellation, install_cancellation_for, present, write_sarif};
use crate::{
    artifact, help_text, render,
    runtime::{self, DefinitionSource, Runner},
};

#[derive(Args)]
#[command(next_help_heading = "Output")]
pub struct Format {
    /// Print the JSON document instead of text
    #[arg(long)]
    pub json: bool,
    /// Write the JSON document to a new FILE instead of printing it
    #[arg(long, value_name = "FILE")]
    pub output: Option<PathBuf>,
}

#[derive(Args)]
#[command(
    override_usage = "projections show [OPTIONS] [REVISION]\n       projections show --all [OPTIONS] [REVISION]\n       projections show --from <FILE> [OPTIONS]",
    long_about = help_text::from_markdown(include_str!("help/show.long-about.md")),
    after_help = help_text::from_markdown(include_str!("help/show.after-help.md"))
)]
pub struct Show {
    /// Revision to show: a commit, branch, tag or working-tree [default: working-tree]
    pub revision: Option<String>,
    /// The projection [default: the only one defined]
    #[arg(short = 'p', long = "projection", value_name = "ID", conflicts_with = "all")]
    pub projection: Option<String>,
    /// Show every projection the revision defines, keeping each one's failure
    #[arg(long, conflicts_with_all = ["definition_revision", "image", "html"])]
    pub all: bool,
    /// Apply the definition and component code from this revision, so extractions of several revisions compare
    #[arg(long, value_name = "REVISION")]
    pub definition_revision: Option<String>,
    /// With --all, also write the structural verification of every projection with rules to a new FILE as SARIF 2.1.0, as projections enforce --sarif does
    #[arg(long, value_name = "FILE", requires = "all")]
    pub sarif: Option<PathBuf>,
    /// Present a saved extraction or comparison document instead of running extractors; with -p, which it must be of, also an extractor's raw output (or a saved extraction edited by hand), which the working tree's definition of that projection normalizes, digests and validates. A file that is none of these is an input error (exit status 2)
    #[arg(long, value_name = "FILE", conflicts_with_all = ["revision", "all", "definition_revision", "container_image"])]
    pub from: Option<PathBuf>,
    /// With --from and --png, --apng, --frames or --html, a folder laid out as .github/projections that holds the saved document's custom renderer as a built bundle (index.html and renderer.json) [default: the repository's renderer at the document's revision, else in the working tree, else a projections folder beside the document's documents/ folder]
    #[arg(long, value_name = "DIR", requires = "from")]
    pub projections: Option<PathBuf>,
    #[command(flatten)]
    pub format: Format,
    #[command(flatten)]
    pub png: Png,
    #[command(flatten)]
    pub execution: Execution,
}

#[derive(Args)]
#[command(
    override_usage = "projections compare [OPTIONS] <BASE>[..<HEAD>]\n       projections compare --all [OPTIONS] <BASE>[..<HEAD>]\n       projections compare --before-extraction <FILE> --after-extraction <FILE> [-p <ID>] [--comparator <FILE>]",
    long_about = help_text::from_markdown(include_str!("help/compare.long-about.md")),
    after_help = help_text::from_markdown(include_str!("help/compare.after-help.md"))
)]
pub struct Compare {
    /// <BASE>[..<HEAD>] or <BASE>...<HEAD>
    #[arg(value_name = "RANGE")]
    pub range: Option<String>,
    /// The projection [default: the only one defined]
    #[arg(short = 'p', long = "projection", value_name = "ID", conflicts_with = "all")]
    pub projection: Option<String>,
    /// Compare every projection either revision defines, keeping each one's failure
    #[arg(long, conflicts_with_all = ["image", "html"])]
    pub all: bool,
    /// Which revision's projection definition and component code to apply to both revisions [default: base, or the working tree's when neither revision defines the projection]
    #[arg(long, value_enum)]
    pub definition: Option<Definition>,
    /// Apply this revision's definition and component code to both instead, for example working-tree to try uncommitted projection code on real history
    #[arg(long, value_name = "REVISION", conflicts_with_all = ["definition", "all"])]
    pub definition_revision: Option<String>,
    /// Compare two saved extractions instead of running extractors. With -p ID, which they must be of, either may also be extractor output (or a saved extraction edited by hand), made a document with the working tree's definition of ID. A file that is none of these is an input error (exit status 2)
    #[arg(long, value_name = "FILE", requires = "after_extraction",
        conflicts_with_all = ["range", "all", "container_image"])]
    pub before_extraction: Option<PathBuf>,
    /// The saved extraction to compare with --before-extraction
    #[arg(long, value_name = "FILE", requires = "before_extraction")]
    pub after_extraction: Option<PathBuf>,
    /// The custom comparator file the saved extractions' definition names [default with -p: the working tree's]; for a definition with the default comparator, a comparator file to apply in its place
    #[arg(long, value_name = "FILE", requires = "before_extraction")]
    pub comparator: Option<PathBuf>,
    #[command(flatten)]
    pub format: Format,
    #[command(flatten)]
    pub png: Png,
    #[command(flatten)]
    pub execution: Execution,
}

/// The projection a command applies to: the one named, or the only one defined.
pub(super) fn projection(runner: &Runner, named: Option<String>, reference: &str) -> Result<String> {
    if let Some(id) = named {
        return Ok(id);
    }
    let definitions = runner.discover(reference)?;
    let ids: Vec<&str> = definitions.iter().filter_map(|definition| definition["id"].as_str()).collect();
    match ids[..] {
        [id] => Ok(id.to_owned()),
        [] => bail!(
            "{reference} defines no projections. Find the built-in ones that apply with projections explore, or make one with projections init <id>"
        ),
        _ => bail!("Choose a projection with -p: {} defines {}", reference, ids.join(", ")),
    }
}

/// The runner, trying the built-in definition `projections explore` proposes for `named` when neither the working tree
/// nor any of `references` (the revisions the command reads) defines it, as a sweep and the viewer do, so a candidate
/// can be shown before it is adopted; and a notice saying so. Without a working tree (a bare repository) explore
/// proposes nothing, so the runner is unchanged. A working tree's definition file of `named` that isn't valid is an
/// error, never a reason to try the candidate ([`Runner::require_definition_file_valid`]).
fn with_candidate(runner: Runner, named: Option<&str>, references: &[&str]) -> Result<(Runner, Option<String>)> {
    let Some(id) = named else {
        return Ok((runner, None));
    };
    runner.require_definition_file_valid(id)?;
    let defines = |reference: &str| {
        runner
            .discover(reference)
            .map(|definitions| definitions.iter().any(|definition| definition["id"] == id))
    };
    match defines("working-tree") {
        Ok(false) if references.iter().all(|reference| defines(reference).is_ok_and(|defined| !defined)) => {}
        _ => return Ok((runner, None)),
    }
    let root = runner.repository_root()?;
    let Ok(candidates) = crate::explore::candidates(&runner, &root) else {
        return Ok((runner, None));
    };
    let trials: Vec<_> = crate::explore::trials(&candidates)
        .into_iter()
        .filter(|trial| trial["id"] == id)
        .collect();
    if trials.is_empty() {
        return Ok((runner, None));
    }
    let notice = format!(
        "{id} isn't adopted here; this uses the built-in definition that projections explore proposes. Run projections adopt {id} to keep it."
    );
    Ok((runner.with_trials(trials)?, Some(notice)))
}

/// The built bundle that draws a saved document's custom renderer, when it isn't the repository's: the one in
/// `--projections`, else, when the repository has no such renderer at the document's revision or in its working tree,
/// the one in the projections folder beside the document. `None` for a built-in renderer or the repository's own.
fn saved_renderer(runner: &Runner, document: &Value, file: &Path, projections: Option<&Path>) -> Result<Option<PathBuf>> {
    if projections.is_some() {
        return crate::document_renderer::locate(document, Some(file), projections);
    }
    let Some(revision) = crate::snapshot::definition_revision(document, DefinitionSource::Base) else {
        return Ok(None);
    };
    let definition = crate::document_renderer::definition(document);
    if crate::document_renderer::bundle(document).is_none()
        || crate::document_renderer::renderer_revision(&runner.repo, definition, &revision).is_ok()
    {
        return Ok(None);
    }
    Ok(crate::document_renderer::locate(document, Some(file), None).ok().flatten())
}

pub async fn show(directory: &Path, args: Show) -> Result<()> {
    ready_to_draw(&args.png, args.from.is_none().then_some(false))?;
    if let Some(file) = &args.from {
        let document = Runner::at_checkout(directory.to_path_buf(), false).extraction_input(
            file,
            args.projection.as_deref(),
            runtime::Accepted::PRESENTED,
        )?;
        let text = |document: &Value| {
            if document["format"] == "projections.comparison" {
                render::comparison(document, &[])
            } else {
                render::extraction(document)
            }
        };
        // Nothing is extracted; --trust lets the definition's custom renderer draw the image.
        let runner = Runner::at_checkout(directory.to_path_buf(), args.execution.trust);
        let cancel = Arc::new(AtomicBool::new(false));
        install_cancellation_for(cancel.clone())?;
        return present_and_draw(document, &args.format, &args.png, text, &[], async |document| {
            let bundle = if args.png.draws() {
                saved_renderer(&runner, &document, file, args.projections.as_deref())?
            } else {
                None
            };
            draw_with(&args.png, document, &runner, DefinitionSource::Base, None, bundle, cancel).await
        })
        .await;
    }
    let reference = args.revision.as_deref().unwrap_or("working-tree");
    let references: Vec<&str> = [Some(reference), args.definition_revision.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let (runner, candidate) = with_candidate(args.execution.runner(directory)?, args.projection.as_deref(), &references)?;
    install_cancellation(&runner)?;
    if args.all {
        let (value, rules) = runner.show_all_with_rules(reference, &[])?;
        if let Some(path) = &args.sarif {
            write_sarif(path, &super::enforce::batch_sarif(&value, &rules))?;
        }
        present(&value, &args.format, || render::batch(&value), &[])?;
        return batch_failed(&value);
    }
    let id = projection(&runner, args.projection, args.definition_revision.as_deref().unwrap_or(reference))?;
    // Without --definition-revision, a revision that doesn't define the projection is extracted with the working
    // tree's definition, as compare does.
    let (value, fallback) = runner.show_by_default(&id, reference, args.definition_revision.as_deref())?;
    let unprojected = runner.take_ci_notices();
    let said: Vec<String> = candidate.iter().chain(&fallback).chain(&unprojected).cloned().collect();
    let notices: Vec<String> = said.iter().cloned().chain(artifact::missing_input_notice(&value)).collect();
    let text = |value: &Value| {
        let mut text = render::extraction(value);
        for notice in &said {
            text.push_str(&format!("\nNote: {notice}\n"));
        }
        text
    };
    present_and_draw(value, &args.format, &args.png, text, &notices, async |value| {
        // The image draws with the renderer of the definition that applied.
        let definition_revision = renderer_revision(&runner, args.definition_revision.as_deref(), fallback.is_some())?;
        draw_with(
            &args.png,
            value,
            &runner,
            DefinitionSource::Base,
            definition_revision,
            None,
            runner.cancel.clone(),
        )
        .await
    })
    .await
}

/// Prints `document` as [`present`] does and draws what the image options ask for. With `--json` on stdout the image
/// is drawn first, so a drawing that fails leaves only its `projections.error` document there: stdout holds one JSON
/// document, as for every other `--json` failure.
async fn present_and_draw(
    document: Value,
    format: &Format,
    png: &Png,
    text: impl FnOnce(&Value) -> String,
    notices: &[String],
    draw: impl AsyncFnOnce(Value) -> Result<Drawn>,
) -> Result<()> {
    // The document is out whatever the image came to; an incomplete one fails the command after it (`Drawn::outcome`).
    if png.draws() && format.json && format.output.is_none() {
        let drawn = draw(document.clone()).await?;
        present(&document, format, || text(&document), notices)?;
        return drawn.outcome();
    }
    present(&document, format, || text(&document), notices)?;
    draw(document).await?.outcome()
}

pub async fn compare(directory: &Path, args: Compare) -> Result<()> {
    if let Some(before) = &args.before_extraction {
        return compare_saved(directory, &args, before).await;
    }
    ready_to_draw(&args.png, Some(true))?;
    let range = args
        .range
        .context("Name the revisions to compare: projections compare <BASE>[..<HEAD>]; one revision compares with the working tree")?;
    let runner = args.execution.runner(directory)?;
    let (before, after) = runner.resolve_range(&range)?;
    let references: Vec<&str> = [Some(before.as_str()), Some(after.as_str()), args.definition_revision.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let (runner, candidate) = with_candidate(runner, args.projection.as_deref(), &references)?;
    install_cancellation(&runner)?;
    let source = args.definition.map_or(DefinitionSource::Base, DefinitionSource::from);
    if args.all {
        let value = runner.compare_all(&before, &after, &[], source)?;
        present(&value, &args.format, || render::batch(&value), &[])?;
        return batch_failed(&value);
    }
    let id = projection(
        &runner,
        args.projection,
        match &args.definition_revision {
            Some(revision) => revision,
            None if source == DefinitionSource::Base => &before,
            None => &after,
        },
    )?;
    let (mut compared, working_tree_definition) = match (&args.definition_revision, args.definition) {
        (Some(revision), _) => (runner.compare_using(&id, &before, &after, revision)?, false),
        (None, Some(_)) => (runner.compare_with(&id, &before, &after, source)?, false),
        (None, None) => runner.compare_by_default(&id, &before, &after)?,
    };
    if let Some(notice) = candidate {
        compared.notices.insert(0, notice);
        artifact::set_notices(&mut compared.document, &compared.notices);
        compared.notices = artifact::notices(&compared.document);
    }
    let notices = compared.notices;
    present_and_draw(
        compared.document,
        &args.format,
        &args.png,
        |document| render::comparison(document, &notices),
        &notices,
        async |document| {
            let definition_revision = renderer_revision(&runner, args.definition_revision.as_deref(), working_tree_definition)?;
            draw_with(
                &args.png,
                document,
                &runner,
                source,
                definition_revision,
                None,
                runner.cancel.clone(),
            )
            .await
        },
    )
    .await
}

/// `compare --before-extraction FILE --after-extraction FILE`: two saved
/// extractions (or, with `-p ID`, extractor output) compared without running
/// an extractor.
async fn compare_saved(directory: &Path, args: &Compare, before_file: &Path) -> Result<()> {
    ready_to_draw(&args.png, Some(true))?;
    // Nothing is extracted; --trust lets the definition's custom renderer draw the image.
    let runner = Runner::at_checkout(directory.to_path_buf(), args.execution.trust);
    let id = args.projection.as_deref();
    let before = runner.extraction_input(before_file, id, runtime::Accepted::EXTRACTION)?;
    let after_file = args.after_extraction.as_deref().context("Missing after extraction")?;
    let after = runner.extraction_input(after_file, id, runtime::Accepted::EXTRACTION)?;
    // The comparator file: as given, else (with -p) the one the working tree's definition names.
    let comparator = match (&args.comparator, artifact::custom_comparator(&before["provenance"]["definition"])) {
        (Some(path), _) => Some((
            artifact::read_artifact(path, artifact::MAX_DOCUMENT_BYTES)?,
            path.display().to_string(),
        )),
        (None, Some(path)) if id.is_some() => {
            let file = runner.repository_root()?.join(crate::project::resolve(path)?);
            Some((artifact::read_artifact(&file, artifact::MAX_DOCUMENT_BYTES)?, path.to_owned()))
        }
        (None, _) => None,
    };
    let mut value = artifact::compare_extractions_from(
        &before,
        &after,
        comparator.as_ref().map(|(bytes, _)| bytes.as_slice()),
        comparator.as_ref().map(|(_, file)| file.as_str()),
    )?;
    // Each side by its file, not as the working tree or a revision this command never read: the text names the files as
    // given, and the document only their names, as a saved document holds no path of the machine that made it.
    let after_file = args.after_extraction.as_deref().context("Missing after extraction")?;
    let was = render::saved_side(&render::shown_path(before_file), &value["before"]);
    let now = render::saved_side(&render::shown_path(after_file), &value["after"]);
    let (was_named, now_named) = (
        render::saved_side(&render::file_name(before_file), &value["before"]),
        render::saved_side(&render::file_name(after_file), &value["after"]),
    );
    let mut notices = artifact::notices(&value);
    notices.insert(
        0,
        format!("Compared saved extractions: before is {was_named}, after is {now_named}."),
    );
    artifact::set_notices(&mut value, &notices);
    // Its attribution notices, as `compare <range>` says them beside a JSON document; the rest name the files. A
    // comparator file applied in place of the definition's default comparator is said too.
    let overridden: Vec<String> = artifact::override_notice_of(&value).into_iter().collect();
    let said = artifact::ordered_notices(&value, &overridden, artifact::MAX_NOTICES);
    let cancel = Arc::new(AtomicBool::new(false));
    install_cancellation_for(cancel.clone())?;
    present_and_draw(
        value,
        &args.format,
        &args.png,
        |value| render::comparison_of(value, &overridden, Some((&was, &now))),
        &said,
        async |value| draw(&args.png, value, &runner, DefinitionSource::Base, cancel).await,
    )
    .await
}
