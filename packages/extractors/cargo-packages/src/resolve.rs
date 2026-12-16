//! Running Cargo: `cargo metadata` for a revision's workspace, against the lockfile the revision holds and never one Git
//! ignores, without installing a toolchain.

use crate::constants::{APPROXIMATE, LOCKFILE, LOCKFILE_PATH_SINCE, UNLOCKED};
use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, canonical, execute, parse_json, text};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The Cargo executable, run in `root` without installing a toolchain.
struct Cargo<'a> {
    cx: &'a Context,
    root: &'a Path,
    program: &'a str,
}

impl Cargo<'_> {
    fn run(&self, arguments: &[&str]) -> Result<String> {
        let argv = std::iter::once(self.program)
            .chain(arguments.iter().copied())
            .map(str::to_owned)
            .collect();
        // Never a toolchain install mid-extraction (a pinned `rust-toolchain.toml`'s, say): concurrent extractions
        // would each start one into whatever rustup home they find, and race.
        let environment = BTreeMap::from([("RUSTUP_AUTO_INSTALL".to_owned(), "0".to_owned())]);
        execute(self.cx, self.root, argv, None, environment, true).map_err(|error| {
            if format!("{error:#}").contains("is not installed") {
                error.context(
                    "cargo-dependencies uses an installed rustup toolchain and never installs one: install the toolchain the project pins with `rustup toolchain install`, and grant `RUSTUP_HOME` and `CARGO_HOME` in `execution.environment` when rustup isn't in your home directory",
                )
            } else {
                error
            }
        })
    }

    fn json(&self, arguments: &[&str]) -> Result<Value> {
        parse_json(&self.run(arguments)?).context("Extractor tool did not produce valid JSON")
    }
}

/// `cargo --version`'s `(major, minor)`: `cargo 1.97.1 (c980f4866 2026-06-30)`.
pub(crate) fn cargo_release(version: &str) -> Option<(u64, u64)> {
    let mut parts = version.split_whitespace().nth(1)?.split(['.', '-']);
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Cargo's resolved metadata for `manifest`, run with the Cargo executable `program` (with trust), a function of the
/// revision: Cargo reads the workspace's `Cargo.lock` only when the revision holds it, never one Git ignores (a
/// developer's, in place, or one an earlier extraction left in a reused workspace). From Cargo 1.97 it resolves against
/// a scratch copy, so the checkout is never written either. Returns a limitation when the result also depends on the
/// registry at extraction time.
pub fn resolve(cx: &Context, manifest: &Path, program: &str) -> Result<(Value, Option<String>)> {
    let cargo = &Cargo {
        cx,
        root: cx.root(),
        program,
    };
    let manifest_arg = manifest.to_string_lossy().into_owned();
    let release = cargo_release(&cargo.run(&["--version"])?);
    let located = cargo.json(&[
        "locate-project",
        "--workspace",
        "--message-format",
        "json",
        "--manifest-path",
        &manifest_arg,
    ])?;
    let workspace = Path::new(text(&located["root"], "locate-project root")?)
        .parent()
        .context("Cargo located a workspace manifest without a directory")?;
    let on_disk = workspace.join(LOCKFILE);
    let tracked = revision_lockfile(cargo.cx, workspace)?;
    let mut metadata = vec!["metadata", "--format-version", "1", "--manifest-path", &manifest_arg];
    let unlocked = UNLOCKED;
    let stale = |path: &str, updated: &str| {
        format!(
            "{path} doesn't match its manifests at this revision, so Cargo updated {updated}, choosing the versions it had to from the registry as it was at extraction time."
        )
    };
    if release.is_some_and(|release| release >= LOCKFILE_PATH_SINCE) {
        let scratch = tempfile::Builder::new().prefix("projections-cargo-lock-").tempdir()?;
        let lockfile = scratch.path().join(LOCKFILE);
        let seed = match &tracked {
            Some(_) => Some(fs::read(&on_disk).with_context(|| format!("Cannot read {}", on_disk.display()))?),
            None => None,
        };
        if let Some(seed) = &seed {
            fs::write(&lockfile, seed)?;
        }
        let setting = format!(
            "resolver.lockfile-path={}",
            serde_json::to_string(lockfile.to_str().context("Non-UTF-8 temporary directory")?)?
        );
        metadata.extend(["--config", &setting]);
        let model = cargo.json(&metadata)?;
        let limitation = match (&tracked, seed) {
            (None, _) => Some(unlocked.to_owned()),
            (Some(path), Some(seed)) if fs::read(&lockfile).ok().as_ref() != Some(&seed) => Some(stale(path.as_str(), "a copy")),
            _ => None,
        };
        return Ok((model, limitation));
    }
    // An older Cargo reads and writes the workspace's own lockfile.
    if let Some(path) = &tracked {
        let before = fs::read(&on_disk).ok();
        let model = cargo.json(&metadata)?;
        let limitation = (fs::read(&on_disk).ok() != before).then(|| stale(path.as_str(), "it"));
        return Ok((model, limitation));
    }
    let leftover = on_disk.exists();
    if leftover && cargo.cx.mode() != "in-place" {
        // A lockfile Git ignores in a copy Projections owns is left from an earlier extraction.
        fs::remove_file(&on_disk).with_context(|| format!("Cannot remove {}", on_disk.display()))?;
    }
    let model = cargo.json(&metadata);
    if !leftover || cargo.cx.mode() != "in-place" {
        // Cargo wrote it; no later extraction should read it.
        let _ = fs::remove_file(&on_disk);
    }
    let limitation = if leftover && cargo.cx.mode() == "in-place" {
        APPROXIMATE
    } else {
        unlocked
    };
    Ok((model?, Some(limitation.to_owned())))
}

/// The repository-relative path of `workspace`'s `Cargo.lock` when the examined revision holds it: a file Git lists
/// there (not one it ignores) in the scope.
pub fn revision_lockfile(cx: &Context, workspace: &Path) -> Result<Option<String>> {
    let Some(repository) = cx.repository_root() else {
        return Ok(None);
    };
    let workspace = canonical(workspace).with_context(|| format!("Cannot resolve {}", workspace.display()))?;
    let Ok(relative) = workspace.strip_prefix(repository) else {
        return Ok(None);
    };
    let mut parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.push(LOCKFILE.into());
    let lockfile = parts.join("/");
    Ok(cx.repository_files()?.binary_search(&lockfile).is_ok().then_some(lockfile))
}
