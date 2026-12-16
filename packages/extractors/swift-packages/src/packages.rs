//! The package and the local packages it depends on inside the project, each with its manifest, and how the manifests
//! are read.

use crate::constants::{MANIFEST, VARIANT_EXTENSION, VARIANT_PREFIX};
use anyhow::{Context as _, Result, anyhow, bail};
use projections_extractor_sdk::{Context, Scratch, basename, input, parent, path, run};
use projections_extractor_swift_support::manifest::{Manifest, Source, dump, statics};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// How the manifests are read, from `inputs.manifest` and `inputs.manifestJsonPath` ([`mode`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Read `Package.swift` without running it.
    Static,
    /// Run `swift` (`swift package dump-package`) for each package, with trust.
    DumpPackage { swift: String },
    /// Import the root package's dump-package output from this project-relative file; local packages are read
    /// statically.
    Imported(String),
}

/// How a package's manifest was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// From `Package.swift`, without running it.
    Static,
    /// By SwiftPM, which compiled and ran it.
    DumpPackage,
    /// From dump-package output the definition names.
    Imported,
}

impl Read {
    /// How `metadata.packages` says it was read: `static`, `dump-package` or `imported`.
    pub fn name(self) -> &'static str {
        match self {
            Read::Static => "static",
            Read::DumpPackage => "dump-package",
            Read::Imported => "imported",
        }
    }
}

/// One package the project holds, with its manifest.
#[derive(Clone, Debug)]
pub struct Package {
    /// The package's project-relative directory; empty for the project's root.
    pub dir: String,
    /// Its directory relative to the root package's: `.` for the root package.
    pub place: String,
    pub manifest: Manifest,
    /// How its manifest was read.
    pub how: Read,
}

impl Package {
    /// The directory as IDs show it, relative to the root package's.
    pub fn place(&self) -> &str {
        &self.place
    }

    /// Its entry in `metadata.packages`: its path, name, tools version and how its manifest was read.
    pub fn describe(&self) -> Value {
        json!({"path": if self.dir.is_empty() { "." } else { &self.dir }, "name": self.manifest.name, "toolsVersion": self.manifest.tools_version, "manifest": self.how.name()})
    }
}

/// How the definition's inputs read the manifests: `inputs.manifest` (`static`, the default, or `dump-package`), or
/// `inputs.manifestJsonPath` to import dump-package output, which `dump-package` can't be combined with.
pub fn mode(definition: &Value) -> Result<Mode> {
    let inputs = &definition["inputs"];
    let imported = inputs
        .get("manifestJsonPath")
        .map(|_| input(definition, "manifestJsonPath", None))
        .transpose()?;
    match (input(definition, "manifest", Some("static"))?, imported) {
        ("static", None) => Ok(Mode::Static),
        ("static", Some(path)) => Ok(Mode::Imported(path.to_owned())),
        ("dump-package", None) => Ok(Mode::DumpPackage {
            swift: input(definition, "swiftPath", Some("swift"))?.to_owned(),
        }),
        ("dump-package", Some(_)) => {
            bail!("`inputs.manifestJsonPath` imports dump-package output; it can't be combined with `inputs.manifest: \"dump-package\"`")
        }
        (other, _) => bail!("`inputs.manifest` must be \"static\" or \"dump-package\", not {other:?}"),
    }
}

/// `name` in the project-relative directory `dir` (empty or `.` for the project's root).
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir == "." {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// The package in the project-relative directory `root` and, breadth first, every local package it depends on that is
/// inside the project, each read as `mode` says.
pub fn read(cx: &Context, root: &str, mode: &Mode) -> Result<Vec<Package>> {
    let mut queue = VecDeque::from([root.to_owned()]);
    let mut seen = BTreeSet::new();
    let mut packages = Vec::new();
    while let Some(dir) = queue.pop_front() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let (manifest, how) = match mode {
            Mode::Imported(file) if dir == root => (
                dump::read(&cx.read_json(file)?).with_context(|| format!("{file} isn't dump-package output"))?,
                Read::Imported,
            ),
            Mode::DumpPackage { swift } => (dumped(cx, root, &dir, swift)?, Read::DumpPackage),
            _ => (statically(cx, &dir)?, Read::Static),
        };
        for dependency in &manifest.dependencies {
            if let Source::Local(path) = &dependency.source
                && let Some(local) = local_dir(&dir, path)
                && cx.exists(&join(&local, MANIFEST))?
            {
                queue.push_back(local);
            }
        }
        let place = relative(&dir, root);
        packages.push(Package { dir, place, manifest, how });
    }
    Ok(packages)
}

/// The manifest in `dir`, read without running it.
pub fn statically(cx: &Context, dir: &str) -> Result<Manifest> {
    let file = join(dir, MANIFEST);
    let source = cx.read_source(&file)?;
    statics::read(&source).map_err(|error| {
        anyhow!(
            "{file} {error}. Reading the manifest without running it can't follow that: set `inputs.manifest` to \"dump-package\" \
             to have SwiftPM evaluate it (requires --trust), or import `swift package dump-package` output with `inputs.manifestJsonPath`"
        )
    })
}

/// SwiftPM's own evaluation of the manifest in `dir`, which compiles and runs it. A relative `swift` (`./bin/swift`)
/// is from the root package's directory `top`, wherever a local package's manifest is dumped.
pub fn dumped(cx: &Context, top: &str, dir: &str, swift: &str) -> Result<Manifest> {
    cx.require_trust()?;
    let root = cx.root();
    let package = path(root, if dir.is_empty() { "." } else { dir }, false, false)?;
    let scratch = Scratch::temporary("swiftpm")?;
    let resolved;
    // A rooted path (`/opt/swift/bin/swift`, which isn't absolute on Windows) is left as it is.
    let swift = if swift.contains(['/', '\\']) && !std::path::Path::new(swift).has_root() {
        resolved = root
            .join(if top.is_empty() { "." } else { top })
            .join(swift)
            .to_string_lossy()
            .into_owned();
        resolved.as_str()
    } else {
        swift
    };
    let argv = [swift, "package", "--package-path"]
        .map(str::to_owned)
        .into_iter()
        .chain([
            package.to_string_lossy().into_owned(),
            "--scratch-path".into(),
            scratch.0.to_string_lossy().into_owned(),
        ])
        .chain(["dump-package".to_owned()])
        .collect();
    let document = run(cx, &package, argv, None, BTreeMap::new())?;
    dump::read(&document).with_context(|| format!("`swift package dump-package` for {}", join(dir, MANIFEST)))
}

/// The project-relative directory a local dependency's `path` names from the package in `dir`, when it's inside the
/// project.
pub fn local_dir(dir: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// `dir` relative to `root`, both project-relative: `.` when they're the same.
fn relative(dir: &str, root: &str) -> String {
    let split = |path: &str| {
        path.split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (dir, root) = (split(dir), split(root));
    let common = dir.iter().zip(&root).take_while(|(a, b)| a == b).count();
    let mut parts = vec!["..".to_owned(); root.len() - common];
    parts.extend(dir[common..].iter().cloned());
    if parts.is_empty() { ".".into() } else { parts.join("/") }
}

/// What reading the manifests statically leaves out: version-specific manifests (`Package@swift-6.0.swift`) a matching
/// toolchain uses instead.
pub fn limitations(cx: &Context, packages: &[Package]) -> Result<Vec<String>> {
    let mut limitations = Vec::new();
    for package in packages.iter().filter(|package| package.how == Read::Static) {
        let variants: Vec<&str> = cx
            .files()?
            .iter()
            .filter(|file| parent(file) == package.dir && basename(file).starts_with(VARIANT_PREFIX) && file.ends_with(VARIANT_EXTENSION))
            .map(|file| basename(file))
            .collect();
        if !variants.is_empty() {
            limitations.push(format!(
                "{} also has {}, which SwiftPM uses instead of Package.swift with a matching toolchain; set `inputs.manifest` to \"dump-package\" to read the one it picks.",
                if package.dir.is_empty() { "." } else { &package.dir },
                variants.join(", ")
            ));
        }
    }
    Ok(limitations)
}
