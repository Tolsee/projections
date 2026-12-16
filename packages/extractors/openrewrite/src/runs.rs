//! Which OpenRewrite run's tables to read when the extractor finds them itself
//! (`inputs.tables` unset). Each run of a recipe with data-table export writes
//! a directory named after when it started, under the directory the build
//! started in, and they pile up until the build directory is cleaned: the
//! newest is the latest run's. A build that runs the recipe once per module
//! writes one of those directories per module instead, which reading only the
//! newest would silently cut down to its last module, so that fails
//! ([`one_run_per_build`]).

use crate::{
    basename,
    graph::{Options, module_of, project_source},
    tables,
};
use anyhow::{Result, bail};
use projections_extractor_sdk::Context;
use std::collections::{BTreeMap, BTreeSet};

/// The directory holding `file`, `""` for the project's own.
pub fn parent(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// The latest of several OpenRewrite runs' table directories, when they're
/// siblings named after when each run started (`yyyy-MM-dd_HH-mm-ss-SSS`, as
/// Maven and Gradle name them), so the greatest name is the newest run's.
pub fn newest_run<'a>(directories: &BTreeSet<&'a str>) -> Option<&'a str> {
    let siblings = parent(directories.first()?);
    directories
        .iter()
        .all(|directory| parent(directory) == siblings && run_timestamp(basename(directory)))
        .then(|| directories.last().copied())
        .flatten()
}

/// Whether `name` is a run's timestamp: `yyyy-MM-dd_HH-mm-ss`, with or
/// without `-SSS` milliseconds.
fn run_timestamp(name: &str) -> bool {
    const SHAPE: &[u8] = b"0000-00-00_00-00-00";
    let (time, millis) = name.as_bytes().split_at(SHAPE.len().min(name.len()));
    let shaped = |bytes: &[u8], shape: &[u8]| {
        bytes.len() == shape.len()
            && bytes
                .iter()
                .zip(shape)
                .all(|(byte, shape)| if *shape == b'0' { byte.is_ascii_digit() } else { byte == shape })
    };
    shaped(time, SHAPE) && (millis.is_empty() || shaped(millis, b"-000"))
}

/// What a run's tables (`files`) cover, as the graph places them: the build
/// modules of the source files `TypeUses` and `MethodCalls` rows name (read
/// from `options.root`, relative to the project), and the build projects
/// `DependenciesInUse` rows name, as `project <name>`. A file that isn't one of
/// the tables covers nothing. The newest run (`strict`) is the one read, so a
/// table of it that doesn't parse fails with its own error; an older run's is
/// skipped, since it isn't read.
fn coverage(cx: &Context, files: &[&String], options: &Options, strict: bool) -> Result<BTreeSet<String>> {
    let mut covered = BTreeSet::new();
    for file in files {
        let table = match cx.read_source(file).and_then(|text| tables::read(file, &text)) {
            Ok(Some(table)) => table,
            Ok(None) => continue,
            Err(error) if strict => return Err(error),
            Err(_) => continue,
        };
        for row in &table.rows {
            if table.table == tables::Table::DependenciesInUse {
                covered.insert(format!("project {}", row[0]));
            } else if let Some(source) = project_source(options, &row[0]) {
                covered.insert(module_of(&source).to_owned());
            }
        }
    }
    Ok(covered)
}

/// Fails when the sibling runs among `found` (table files, by directory) are
/// one run per build module rather than runs of the whole build that piled up:
/// when an older run covers a build module or project ([`coverage`]) the
/// newest run (`newest`) doesn't. rewrite-maven-plugin's `runPerSubmodule`
/// runs the recipe once for each module, and every run writes its own
/// timestamped directory under the directory Maven started in, so the newest
/// holds only the last module's tables. The message says how to get one run
/// that covers the whole build, or, when they really are separate runs of the
/// whole build (whose newest no longer finds anything in a module), to clean
/// them.
pub fn one_run_per_build(cx: &Context, found: &[&String], newest: &str, options: &Options) -> Result<()> {
    let mut by_run: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    for file in found {
        by_run.entry(parent(file)).or_default().push(file);
    }
    let latest = coverage(cx, by_run.get(newest).map_or(&[][..], Vec::as_slice), options, true)?;
    let mut elsewhere = BTreeSet::new();
    for (run, files) in &by_run {
        if *run != newest {
            let older = coverage(cx, files, options, false)?;
            elsewhere.extend(older.into_iter().filter(|covered| !latest.contains(covered)));
        }
    }
    if elsewhere.is_empty() {
        return Ok(());
    }
    let runs = parent(newest);
    bail!(
        "The OpenRewrite runs in {} cover different build modules: the newest, {}, has no tables for {}, \
         which older runs there cover. rewrite-maven-plugin's runPerSubmodule writes one run per module there, \
         and only one run can be read, so run the recipe once for the whole build instead (without \
         runPerSubmodule, its default). If they are separate runs of the whole build, delete the older ones \
         (or clean the build directory) and run the recipe again",
        if runs.is_empty() { "." } else { runs },
        basename(newest),
        elsewhere.into_iter().collect::<Vec<_>>().join(", ")
    );
}
