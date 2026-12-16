//! Reading a revision's assets: importing the assets files the definition names, or restoring each of its projects
//! with the repository's own `dotnet` into a private folder.

use crate::assets::Project;
use crate::constants::{MISSING_WORKLOAD, PROJECT_EXTENSIONS, REFUSED, UNREACHABLE_FEED, WINDOWS_ONLY, WINDOWS_TARGETING};
use crate::paths::{located, normalized, unrooted};
use anyhow::{Result, bail, ensure};
use projections_extractor_dotnet_support::Dotnet;
use projections_extractor_sdk::{Context, Scratch, path, read_json, strings};
use serde_json::Value;
use std::collections::BTreeSet;

/// The projects a restore read, and the limitations naming those it skipped, with why.
#[derive(Default)]
pub struct Restored {
    pub projects: Vec<Project>,
    pub skipped: Vec<String>,
}

/// The assets files of the revision that `inputs.assetsPaths` names. One a checkout has on disk but Git ignores isn't
/// part of the revision, so it is named rather than treated as missing. Each is the project at the longest end of its
/// recorded `projectPath` that is a file of the revision, so it has the identity a restore gives it, wherever it was
/// restored; else, or when several assets files are that project's, its own path.
pub fn import(cx: &Context) -> Result<Vec<Project>> {
    let d = cx.definition();
    let declared = strings(&d["inputs"]["assetsPaths"], "inputs.assetsPaths")?;
    ensure!(!declared.is_empty(), "inputs.assetsPaths must name at least one assets file");
    let mut read: Vec<(String, Value, Option<String>)> = vec![];
    let mut files: Option<BTreeSet<&str>> = None;
    for filename in declared {
        let filename = normalized(cx, &filename)?;
        if read.iter().any(|(other, ..)| *other == filename) {
            continue;
        }
        // A revision without a declared assets file (before its project was added) has no packages there.
        if cx.subject_exists(&filename)? {
            let model = cx.read_json(&filename)?;
            let restore = &model["project"]["restore"];
            let recorded = restore["projectPath"].as_str().or_else(|| restore["projectUniqueName"].as_str());
            let path = match recorded {
                Some(recorded) => {
                    let files = match &files {
                        Some(files) => files,
                        None => files.insert(cx.files()?.iter().map(String::as_str).collect()),
                    };
                    located(recorded, files)
                }
                None => None,
            };
            read.push((filename, model, path));
        } else if ignored(cx, &filename) {
            bail!(
                "{filename} is ignored by Git, so it isn't part of the revision. Omit inputs.assetsPaths to restore each revision with the repository's dotnet (requires --trust), or commit the assets"
            );
        }
    }
    // Whichever order they are listed in, assets files of one project are each told apart by where they are.
    let shared = |path: &String| read.iter().filter(|(.., other)| other.as_ref() == Some(path)).count() > 1;
    let unique: Vec<bool> = read
        .iter()
        .map(|(.., path)| path.as_ref().is_some_and(|path| !shared(path)))
        .collect();
    Ok(read
        .into_iter()
        .zip(unique)
        .map(|((source, assets, file), unique)| Project {
            path: file.clone().filter(|_| unique).unwrap_or_else(|| source.clone()),
            file: file.unwrap_or_else(|| source.clone()),
            source,
            assets,
        })
        .collect())
}

/// Whether a checkout has `relative` on disk although it isn't one of the revision's files.
fn ignored(cx: &Context, relative: &str) -> bool {
    matches!(cx.mode(), "in-place" | "workspace")
        && cx
            .directory()
            .and_then(|root| path(root, relative, false, false).ok())
            .is_some_and(|file| file.is_file())
}

/// Restores each project of the revision (`inputs.projects`, else every project file) with the repository's `dotnet`
/// (`inputs.dotnet`), writing its assets to a private folder rather than the project's `obj/`. Each restore covers only
/// its project (`RestoreRecursive=false`): referenced projects are restored as projects of their own, and their assets
/// never overwrite another's. A Windows-only project the SDK refuses on this operating system is restored again with
/// [`WINDOWS_TARGETING`]. A project that can't be restored on its own is skipped and returned as a limitation saying
/// why, rather than failing every other project's restore: one that needs a workload this .NET installation lacks,
/// restores from a package feed that can't be reached or refuses access (a docs sample's private feed, say), is
/// Windows-only and still can't be restored here, or needs properties its build passes (a version, or the SDK it
/// imports only when one is set), which fails or writes no assets. It fails when it skips every project. Requires
/// trust.
pub fn restore(cx: &Context) -> Result<Restored> {
    cx.require_trust()?;
    let d = cx.definition();
    let projects = match d["inputs"].get("projects") {
        Some(value) => {
            let mut present = vec![];
            let declared = strings(value, "inputs.projects")?;
            ensure!(!declared.is_empty(), "inputs.projects must name at least one project file");
            for project in declared {
                // The project's identity, however it is spelled (`./src/App/App.csproj`).
                let project = normalized(cx, &project)?;
                if !present.contains(&project) && cx.subject_exists(&project)? {
                    present.push(project);
                }
            }
            present
        }
        None => {
            let found: Vec<String> = cx
                .files()?
                .iter()
                .filter(|file| PROJECT_EXTENSIONS.iter().any(|extension| file.ends_with(extension)))
                .cloned()
                .collect();
            // A revision without any (before the first was added) has no packages.
            let patterns = PROJECT_EXTENSIONS.map(|extension| format!("**/*{extension}"));
            cx.subject_matches_any(&patterns.each_ref().map(String::as_str), &found)?;
            found
        }
    };
    // A revision without projects (before the first was added) has no packages.
    if projects.is_empty() {
        return Ok(Restored::default());
    }
    let root = cx.root();
    let scratch = Scratch::temporary("nuget")?;
    let mut dotnet = Dotnet::new(cx, &scratch.0)?;
    let (mut assets, mut skipped) = (vec![], vec![]);
    for (index, project) in projects.iter().enumerate() {
        let file = path(root, project, false, false)?;
        dotnet.use_packages(cx, file.parent().unwrap_or(root), &scratch.0)?;
        let output = scratch.0.join("assets").join(index.to_string());
        let arguments = |windows: bool| {
            let mut arguments = vec![
                "restore".into(),
                file.to_string_lossy().into_owned(),
                "-p:RestoreRecursive=false".into(),
                projections_extractor_dotnet_support::NO_AUDIT.into(),
            ];
            if windows {
                arguments.push(WINDOWS_TARGETING.into());
            }
            arguments.extend([
                // MSBuild expects the trailing separator.
                format!("-p:MSBuildProjectExtensionsPath={}{}", output.display(), std::path::MAIN_SEPARATOR),
                "-nodeReuse:false".into(),
                "--disable-build-servers".into(),
                "--nologo".into(),
                "--verbosity".into(),
                "quiet".into(),
            ]);
            arguments
        };
        // Why a restore failed is told from all it said; only then is its report abridged.
        let mut restore = dotnet.run_unabridged(cx, root, arguments(false), None);
        let windows = restore.as_ref().is_err_and(|error| {
            projections_extractor_dotnet_support::said_in_full(error)
                .lines()
                .any(|line| line.contains("error") && line.contains(&format!("{WINDOWS_ONLY}: ")))
        });
        if windows {
            let _ = std::fs::remove_dir_all(&output);
            restore = dotnet.run_unabridged(cx, root, arguments(true), None);
        }
        if let Err(error) = &restore {
            skipped.push(skip(project, error).unwrap_or_else(|| {
                if windows {
                    windows_skip(project, error)
                } else {
                    failed(project, error)
                }
            }));
            continue;
        }
        if !output.join("project.assets.json").is_file() {
            skipped.push(format!(
                "Skipped {project}: restoring it wrote no assets, as for a project that imports the .NET SDK only when its build sets a property."
            ));
            continue;
        }
        let model = read_json(&output, "project.assets.json")?;
        if let Some(error) = logged_error(&model) {
            skipped.push(format!("Skipped {project} ({error}): restoring it failed."));
            continue;
        }
        assets.push(Project {
            path: project.clone(),
            file: project.clone(),
            source: project.clone(),
            assets: model,
        });
    }
    // What MSBuild and NuGet said names the checkout's files by their absolute paths.
    let skipped: Vec<String> = skipped.iter().map(|reason| unrooted(cx, reason)).collect();
    ensure!(
        !assets.is_empty() || skipped.is_empty(),
        "No project could be restored. {} Install the workloads they need (dotnet workload restore), extract Windows-only projects on Windows, grant the restore access to the feeds, grant the environment variables that set the properties their build passes, or list the projects to restore in inputs.projects",
        skipped.join(" ")
    );
    Ok(Restored { projects: assets, skipped })
}

/// The limitation that skips `project`, when its failed restore needs a workload
/// this installation lacks or a feed that can't be reached or refuses access.
fn skip(project: &str, error: &anyhow::Error) -> Option<String> {
    let said = projections_extractor_dotnet_support::said_in_full(error);
    let errors: Vec<&str> = said.lines().filter(|line| line.contains("error")).collect();
    if let Some(workload) = errors.iter().find_map(|line| coded(line, &MISSING_WORKLOAD)) {
        return Some(format!(
            "Skipped {project} ({workload}): it needs a .NET workload this installation lacks."
        ));
    }
    // A feed NuGet ignored after failing to reach it is a warning (NU1801), and the
    // package it would have provided then can't be found (NU1101): that feed is why.
    let diagnostics: Vec<&str> = said
        .lines()
        .filter(|line| line.contains("error") || line.contains("warning"))
        .collect();
    let feed = diagnostics.iter().find_map(|line| coded(line, &UNREACHABLE_FEED)).or_else(|| {
        diagnostics
            .iter()
            .find(|line| REFUSED.iter().any(|status| line.contains(status)))
            .map(|line| {
                message(
                    line.rsplit_once("error : ")
                        .or_else(|| line.rsplit_once("error: "))
                        .map_or(*line, |(_, said)| said),
                )
            })
    })?;
    Some(format!(
        "Skipped {project} ({feed}): a package feed it restores from couldn't be reached or refused access."
    ))
}

/// The limitation that skips the Windows-only `project` whose restore with
/// [`WINDOWS_TARGETING`] failed too, naming its first error: still [`WINDOWS_ONLY`]
/// when the project overrides the property, or what else it failed with, such as
/// a Windows targeting pack its feeds don't have.
fn windows_skip(project: &str, error: &anyhow::Error) -> String {
    match first_error(error) {
        // Its message says to set EnableWindowsTargeting, which the restore already did.
        Some(said) if said.starts_with(WINDOWS_ONLY) => format!(
            "Skipped {project} ({WINDOWS_ONLY}): it targets Windows, which this operating system can't restore it for even with EnableWindowsTargeting."
        ),
        Some(said) => format!(
            "Skipped {project} ({said}): it targets Windows, and restoring it on this operating system with EnableWindowsTargeting failed."
        ),
        None => {
            format!("Skipped {project}: it targets Windows, and restoring it on this operating system with EnableWindowsTargeting failed.")
        }
    }
}

/// The limitation that skips `project`, whose restore failed for any other reason
/// (a package version from a property only its build passes, NU1015, say), naming
/// its first error.
fn failed(project: &str, error: &anyhow::Error) -> String {
    match first_error(error) {
        Some(said) => format!("Skipped {project} ({said}): restoring it failed."),
        None => format!("Skipped {project}: restoring it failed."),
    }
}

/// The first error the failed `dotnet` command in `error`'s chain reported, without
/// the paths MSBuild puts around it: `NU1015: The following PackageReference item(s)
/// do not have a version specified: Example`.
fn first_error(error: &anyhow::Error) -> Option<String> {
    projections_extractor_dotnet_support::said_in_full(error).lines().find_map(|line| {
        let (_, said) = line.split_once(" error ").or_else(|| line.split_once("error "))?;
        let said = message(said.trim_start_matches([':', ' ']));
        (!said.is_empty()).then_some(said)
    })
}

/// The first error a restore logged in its `assets`, as `code: message`.
fn logged_error(assets: &Value) -> Option<String> {
    assets["logs"].as_array()?.iter().find(|log| log["level"] == "Error").map(|log| {
        let said = message(log["message"].as_str().unwrap_or_default());
        match log["code"].as_str() {
            Some(code) => format!("{code}: {said}"),
            None => said,
        }
    })
}

/// The error with one of `codes` that `line` reports, without the paths MSBuild
/// puts around it (they differ between checkouts): `NETSDK1147: To build this
/// project, the following workloads must be installed: maui-android`.
fn coded(line: &str, codes: &[&str]) -> Option<String> {
    codes.iter().find_map(|code| {
        let (_, said) = line.split_once(&format!("{code}: "))?;
        Some(format!("{code}: {}", message(said)))
    })
}

/// An error message without MSBuild's trailing `[project]` or a feed URL's
/// credentials (`https://user:token@host/…`).
fn message(said: &str) -> String {
    let said = said.trim();
    let said = match said.rfind(" [") {
        Some(at) if said.ends_with(']') => &said[..at],
        _ => said,
    };
    projections_extractor_dotnet_support::without_credentials(said.trim_end())
}
