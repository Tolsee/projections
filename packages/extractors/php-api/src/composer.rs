//! What a package's `composer.json` says about its sources: the directories and files its `autoload` names, and
//! whether it is a library at all. `projections explore` calls the same rules through the catalog's `candidacy` to
//! tell a library from an application.

use crate::constants::*;
use anyhow::{Context as _, Result};
use serde_json::Value;

/// The parts of `composer.json` this extractor reads.
pub fn manifest(text: &str) -> Result<Value> {
    let value: Value = serde_json::from_str(projections_extractor_sdk::without_bom(text)).context("composer.json is not valid JSON")?;
    anyhow::ensure!(value.is_object(), "composer.json is not a JSON object");
    Ok(value)
}

/// What one `autoload` (or `autoload-dev`) section names, each path relative to the package's directory.
#[derive(Debug, Default)]
pub struct Autoload {
    /// The directories PSR-4 and PSR-0 map namespaces to, and the directories and files `classmap` scans.
    pub directories: Vec<String>,
    /// The files `files` includes on every request: functions and constants.
    pub files: Vec<String>,
    /// `exclude-from-classmap`'s patterns.
    pub excluded: Vec<String>,
}

impl Autoload {
    pub fn is_empty(&self) -> bool {
        self.directories.is_empty() && self.files.is_empty()
    }
}

/// The paths a mapping's value names: one path, or a list of them (`"Acme\\": ["src/", "lib/"]`).
fn paths(value: &Value) -> Vec<String> {
    match value {
        Value::String(path) => vec![path.clone()],
        Value::Array(items) => items.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// `manifest`'s `section` (`autoload` or `autoload-dev`).
pub fn autoload(manifest: &Value, section: &str) -> Autoload {
    let section = &manifest[section];
    let mut found = Autoload::default();
    for standard in ["psr-4", "psr-0"] {
        if let Some(mapping) = section[standard].as_object() {
            for value in mapping.values() {
                found.directories.extend(paths(value));
            }
        }
    }
    found.directories.extend(paths(&section["classmap"]));
    found.files.extend(paths(&section["files"]));
    found.excluded.extend(paths(&section["exclude-from-classmap"]));
    found.directories = found.directories.iter().map(|path| normalize(path)).collect();
    found.files = found.files.iter().map(|path| normalize(path)).collect();
    found.directories.sort();
    found.directories.dedup();
    found
}

/// A path as Composer writes it (`./src/`, `src`, `""`), as this extractor compares them: without `./` or a trailing
/// slash, empty for the package's own directory.
fn normalize(path: &str) -> String {
    let path = path.trim_start_matches("./").trim_end_matches('/');
    if path == "." { String::new() } else { path.to_owned() }
}

/// `relative` inside `directory`, both relative to the project; empty means the project itself.
pub fn join(directory: &str, relative: &str) -> String {
    match (directory.is_empty(), relative.is_empty()) {
        (true, _) => relative.to_owned(),
        (false, true) => directory.to_owned(),
        (false, false) => format!("{directory}/{relative}"),
    }
}

/// Whether `path` is `directory` or inside it; every path is inside the empty directory.
pub fn inside(path: &str, directory: &str) -> bool {
    directory.is_empty() || path == directory || path.starts_with(&format!("{directory}/"))
}

/// The part of `file` below the source root `root`, when it is `root` or inside it. A classmap root may have `*`
/// wildcards (`src/addons/*/lib`), each matching one directory's name, as Composer's `glob` matches them.
fn below(file: &str, root: &str) -> Option<String> {
    if !root.contains('*') {
        return inside(file, root).then(|| file.strip_prefix(root).unwrap_or(file).trim_start_matches('/').to_owned());
    }
    let mut segments = file.split('/');
    for pattern in root.split('/') {
        if !wildcard(pattern, segments.next()?) {
            return None;
        }
    }
    Some(segments.collect::<Vec<_>>().join("/"))
}

/// Whether the path segment `text` matches `pattern`, whose `*`s match any run of characters.
fn wildcard(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

/// Whether a path below a source root lies in a directory that ships no code: dependencies or a test suite.
fn ignored(below: &str) -> bool {
    below
        .split('/')
        .rev()
        .skip(1)
        .any(|segment| IGNORED_DIRECTORIES.contains(&segment) || segment.starts_with('.'))
}

/// One PHP file the package ships.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub path: String,
}

/// The PHP files a package at `directory` ships, from its `autoload`: every `.php` file under a PSR-4, PSR-0 or
/// classmap path, and each file `files` names, in path order. A file under a directory that ships no code
/// ([`IGNORED_DIRECTORIES`], or a hidden one), under an `autoload-dev` path or matching `exclude-from-classmap` isn't
/// one.
pub fn sources(manifest: &Value, directory: &str, files: &[String]) -> Vec<Source> {
    let shipped = autoload(manifest, "autoload");
    let development = autoload(manifest, "autoload-dev");
    // Each pattern names a file or a directory, with `*` and `**` wildcards: it excludes what it matches and
    // everything inside it, never a sibling that only shares its prefix (`src/Fixtures` leaves `src/FixturesKit.php`).
    let excluded: Vec<_> = shipped
        .excluded
        .iter()
        .flat_map(|pattern| {
            // A pattern is anchored at the package's directory, and may say so with a leading `/`.
            let pattern = join(directory, &normalize(pattern.trim_start_matches('/')));
            [
                projections_extractor_sdk::glob(&pattern).ok(),
                projections_extractor_sdk::glob(&format!("{pattern}/**")).ok(),
            ]
        })
        .flatten()
        .collect();
    let development: Vec<String> = development
        .directories
        .iter()
        .chain(&development.files)
        .filter(|path| !path.is_empty())
        .map(|path| join(directory, path))
        .collect();
    let mut found: Vec<Source> = Vec::new();
    for root in &shipped.directories {
        let root = join(directory, root);
        for file in files.iter().filter(|file| file.ends_with(PHP_EXTENSION)) {
            let Some(below) = below(file, &root) else {
                continue;
            };
            if ignored(&below) || development.iter().any(|path| inside(file, path)) || excluded.iter().any(|pattern| pattern.is_match(file))
            {
                continue;
            }
            found.push(Source { path: file.clone() });
        }
    }
    for file in &shipped.files {
        let path = join(directory, file);
        if files.binary_search(&path).is_ok() {
            found.push(Source { path });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup();
    found
}

/// What explore makes of one `composer.json`.
#[derive(Debug, PartialEq)]
pub enum Package {
    /// A library: its `autoload` ships these files.
    Library(Vec<Source>),
    /// An application (`type: project`, or a Laravel application's `artisan` beside it), whose classes nothing
    /// installs to call: why.
    Application(String),
    /// No code to read: a metapackage, a manifest that only configures tools, or one that can't be read.
    Nothing,
}

/// The rule for what the `composer.json` in `directory` describes, given its `text` and the project's `files`.
/// `type: project` is an application; a declared `type: library` with an `autoload` is a library. Without a type
/// (Composer's default is `library`) or with another (a plugin, a bundle), a package with an `autoload` is a library
/// unless a Laravel application's markers ([`APPLICATION_MARKERS`]) are beside it.
pub fn classify(text: Option<&str>, directory: &str, files: &[String]) -> Package {
    let Some(manifest) = text.and_then(|text| manifest(text).ok()) else {
        return Package::Nothing;
    };
    let kind = manifest["type"].as_str();
    if kind == Some(METAPACKAGE) {
        return Package::Nothing;
    }
    if kind == Some(PROJECT) {
        return Package::Application("declares \"type\": \"project\"".to_owned());
    }
    if autoload(&manifest, "autoload").is_empty() {
        return Package::Nothing;
    }
    if kind != Some("library")
        && let Some(marker) = APPLICATION_MARKERS
            .iter()
            .map(|marker| join(directory, marker))
            .find(|marker| files.binary_search(marker).is_ok())
    {
        return Package::Application(format!("has a Laravel application's {marker}"));
    }
    match sources(&manifest, directory, files) {
        found if found.is_empty() => Package::Nothing,
        found => Package::Library(found),
    }
}

/// The directories a library's `autoload` reads, relative to the project, leaving out one inside another: what a
/// nested package inside one of them is already part of.
pub fn source_roots(manifest: &Value, directory: &str) -> Vec<String> {
    let roots: Vec<String> = autoload(manifest, "autoload")
        .directories
        .iter()
        .map(|root| join(directory, root))
        .collect();
    roots
        .iter()
        .filter(|root| !roots.iter().any(|outer| outer != *root && inside(root, outer)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn listed(files: &[&str]) -> Vec<String> {
        let mut files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        files.sort();
        files
    }

    #[test]
    fn sources_follow_autoload_and_leave_out_tests_development_and_exclusions() {
        let manifest = json!({
            "autoload": {
                "psr-4": {"Acme\\": "src/", "Acme\\Extra\\": ["lib", "./more/"]},
                "classmap": ["legacy/Old.php"],
                "files": ["src/helpers.php", "missing.php"],
                "exclude-from-classmap": ["src/Fixtures/", "src/*/Stubs", "legacy/Old.php"]
            },
            "autoload-dev": {"psr-4": {"Acme\\Tests\\": "src/Testing/Suite"}}
        });
        let files = listed(&[
            "pkg/src/Ledger.php",
            "pkg/src/helpers.php",
            "pkg/src/tests/LedgerTest.php",
            "pkg/src/Fixtures/Sample.php",
            "pkg/src/FixturesKit.php",
            "pkg/src/Testing/Stubs/Clock.php",
            "pkg/src/Testing/Suite/Case.php",
            "pkg/src/Testing/Fake.php",
            "pkg/src/README.md",
            "pkg/lib/Extra.php",
            "pkg/more/vendor/dep/X.php",
            "pkg/legacy/Old.php",
            "pkg/tests/LedgerTest.php",
        ]);
        let paths: Vec<String> = sources(&manifest, "pkg", &files).into_iter().map(|source| source.path).collect();
        assert_eq!(
            paths,
            [
                "pkg/lib/Extra.php",
                "pkg/src/FixturesKit.php",
                "pkg/src/Ledger.php",
                "pkg/src/Testing/Fake.php",
                "pkg/src/helpers.php",
            ]
        );
    }

    #[test]
    fn an_anchored_exclusion_and_a_wildcard_classmap_are_followed() {
        let manifest = json!({
            "autoload": {
                "classmap": ["src/addons/*/lib/", "src/Core.php"],
                "exclude-from-classmap": ["/src/addons/beta/"]
            }
        });
        let files = listed(&[
            "pkg/src/Core.php",
            "pkg/src/addons/alpha/lib/Alpha.php",
            "pkg/src/addons/alpha/lib/tests/AlphaTest.php",
            "pkg/src/addons/beta/lib/Beta.php",
            "pkg/src/addons/gamma/Gamma.php",
            "pkg/src/addons/lib/Stray.php",
        ]);
        let paths: Vec<String> = sources(&manifest, "pkg", &files).into_iter().map(|source| source.path).collect();
        assert_eq!(paths, ["pkg/src/Core.php", "pkg/src/addons/alpha/lib/Alpha.php"]);
        assert!(wildcard("*-kit", "ledger-kit") && wildcard("a*c*e", "abcde") && !wildcard("a*c", "abd"));
    }

    #[test]
    fn a_project_or_a_laravel_application_is_not_a_library() {
        let files = listed(&["app/Models/User.php", "artisan", "src/Ledger.php"]);
        let application = r#"{"type": "project", "autoload": {"psr-4": {"App\\": "app/"}}}"#;
        assert!(matches!(classify(Some(application), "", &files), Package::Application(_)));
        let untyped = r#"{"autoload": {"psr-4": {"App\\": "app/"}}}"#;
        assert_eq!(
            classify(Some(untyped), "", &files),
            Package::Application("has a Laravel application's artisan".to_owned())
        );
        let library = r#"{"type": "library", "autoload": {"psr-4": {"Acme\\": "src/"}}}"#;
        assert!(matches!(classify(Some(library), "", &files), Package::Library(found) if found.len() == 1));
        assert_eq!(classify(Some(r#"{"require-dev": {}}"#), "", &files), Package::Nothing);
        assert_eq!(classify(Some(r#"{"type": "metapackage"}"#), "", &files), Package::Nothing);
        assert_eq!(classify(Some("not json"), "", &files), Package::Nothing);
    }
}
