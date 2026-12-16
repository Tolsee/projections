//! A `composer.json`, read as Composer reads the parts of it a dependency graph needs: the package's name, type and
//! version, what it requires (`require`, `require-dev`), what it replaces and provides, and the path repositories it
//! declares.

use anyhow::{Context as _, Result, bail};
use projections_extractor_sdk::{KeyLines, json_pointer, parse_json, without_bom};
use serde_json::{Map, Value, json};

/// The fields of a requirement map: runtime requirements and development ones.
pub const REQUIRE: &str = "require";
pub const REQUIRE_DEV: &str = "require-dev";

/// A repository's `type` that names a local directory (or a glob of them), whose packages Composer installs from it.
const PATH_REPOSITORY: &str = "path";

/// One package a manifest or a locked package names, with the constraint it gives (`^11.0`, `self.version`, `*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    /// Lowercased, as Composer compares package names.
    pub name: String,
    /// The name as written, the key evidence cites.
    pub written: String,
    /// The constraint as written; `*` when it isn't a string.
    pub constraint: String,
}

/// A `composer.json`.
pub struct Manifest {
    /// The file, as the extractor's context names it.
    pub path: String,
    /// Its directory relative to the extractor's root; empty for the root.
    pub directory: String,
    /// `name`, lowercased.
    pub name: Option<String>,
    /// `type` (`library`, `project`, `metapackage`, `composer-plugin`).
    pub kind: Option<String>,
    /// `version`, when the manifest writes one (most leave it to their VCS tags).
    pub version: Option<String>,
    /// `require`, `require-dev`, `replace` and `provide`, each in name order.
    pub require: Vec<Requirement>,
    pub require_dev: Vec<Requirement>,
    pub replace: Vec<Requirement>,
    pub provide: Vec<Requirement>,
    /// The `url` of each `path` repository, as written (`packages/*`, `../shared`).
    pub path_repositories: Vec<String>,
    /// `config.vendor-dir`, where Composer installs its packages when not `vendor`.
    pub vendor_dir: Option<String>,
    /// The whole manifest, for what a team records in it beyond Composer's fields (`extra`, say).
    pub json: Value,
    lines: KeyLines,
}

impl Manifest {
    /// Reads `source`, the manifest at `path` in `directory`. A byte order mark is ignored, as Composer ignores it.
    pub fn parse(path: &str, directory: &str, source: &str) -> Result<Self> {
        let source = without_bom(source);
        let value = parse_json(source).with_context(|| format!("{path} is not JSON"))?;
        let Value::Object(fields) = &value else {
            bail!("{path} is not a JSON object");
        };
        Ok(Self {
            path: path.to_owned(),
            directory: directory.to_owned(),
            name: fields.get("name").and_then(Value::as_str).map(str::to_lowercase),
            kind: fields.get("type").and_then(Value::as_str).map(str::to_owned),
            version: fields.get("version").and_then(Value::as_str).map(str::to_owned),
            require: requirements(fields.get(REQUIRE)),
            require_dev: requirements(fields.get(REQUIRE_DEV)),
            replace: requirements(fields.get("replace")),
            provide: requirements(fields.get("provide")),
            path_repositories: path_repositories(fields.get("repositories")),
            vendor_dir: value["config"]["vendor-dir"].as_str().map(str::to_owned),
            lines: KeyLines::json(source),
            json: value.clone(),
        })
    }

    /// The manifest as evidence, at the line of the key `keys` lead to (`["require", "laravel/framework"]`, a
    /// requirement's name as written) when it writes one.
    pub fn evidence(&self, keys: &[&str]) -> Value {
        let mut evidence = json!({"kind": "manifest", "source": self.path});
        if let Some(line) = self.lines.line(&json_pointer(keys)) {
            evidence["location"] = json!({"line": line});
        }
        evidence
    }
}

/// A requirement map's entries (`{"php": "^8.2", "symfony/console": "^7.0"}`), names lowercased, in name order. A
/// value that isn't a string constraint is read as no constraint (`*`), as nothing else is valid there.
pub fn requirements(value: Option<&Value>) -> Vec<Requirement> {
    let mut found: Vec<Requirement> = value
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(Map::iter)
        .map(|(name, constraint)| Requirement {
            name: name.to_lowercase(),
            written: name.clone(),
            constraint: constraint.as_str().unwrap_or(ANY).to_owned(),
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found.dedup_by(|later, earlier| later.name == earlier.name);
    found
}

/// The constraint that accepts any version.
const ANY: &str = "*";

/// The `url` of each `path` repository in `repositories`, which Composer accepts as a list or as an object keyed by
/// name. A `{"packagist.org": false}` entry, or any other repository, names no directory.
fn path_repositories(value: Option<&Value>) -> Vec<String> {
    let repositories: Vec<&Value> = match value {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(Value::Object(items)) => items.values().collect(),
        _ => vec![],
    };
    repositories
        .into_iter()
        .filter(|repository| repository["type"] == PATH_REPOSITORY)
        .filter_map(|repository| repository["url"].as_str().map(str::to_owned))
        .collect()
}

/// Whether `name` (lowercased) is a platform package rather than one Composer installs: PHP itself and its builds
/// (`php`, `php-64bit`, `php-ipv6`, `php-zts`, `php-debug`), HHVM, an extension (`ext-*`), a system library PHP links
/// (`lib-*`), or Composer's own APIs (`composer`, `composer-plugin-api`, `composer-runtime-api`). Composer checks these
/// against the running PHP; they are never locked, so they are the project's toolchain requirements, not packages.
pub fn is_platform(name: &str) -> bool {
    const PHP_BUILDS: [&str; 5] = ["php", "php-64bit", "php-ipv6", "php-zts", "php-debug"];
    const COMPOSER: [&str; 4] = ["hhvm", "composer", "composer-plugin-api", "composer-runtime-api"];
    const PREFIXES: [&str; 2] = ["ext-", "lib-"];
    PHP_BUILDS.contains(&name)
        || COMPOSER.contains(&name)
        || PREFIXES
            .iter()
            .any(|prefix| name.strip_prefix(prefix).is_some_and(|rest| !rest.is_empty()))
}

/// The platform requirement that names PHP itself, which a project's card shows on its own (`php`).
pub const PHP: &str = "php";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_packages_are_php_its_extensions_libraries_and_composer() {
        for name in [
            "php",
            "php-64bit",
            "ext-mbstring",
            "ext-pdo_mysql",
            "lib-icu",
            "composer-plugin-api",
            "hhvm",
        ] {
            assert!(is_platform(name), "{name}");
        }
        for name in [
            "phpunit/phpunit",
            "ext-",
            "laravel/framework",
            "composer/installers",
            "symfony/polyfill-php80",
        ] {
            assert!(!is_platform(name), "{name}");
        }
    }

    #[test]
    fn repositories_name_path_directories_as_a_list_or_an_object() {
        let listed = Manifest::parse(
            "composer.json",
            "",
            r#"{"repositories": [{"type": "path", "url": "packages/*"}, {"type": "vcs", "url": "https://example.com/x.git"}, {"packagist.org": false}]}"#,
        )
        .unwrap();
        assert_eq!(listed.path_repositories, ["packages/*"]);
        let keyed = Manifest::parse(
            "composer.json",
            "",
            r#"{"repositories": {"local": {"type": "path", "url": "../shared"}}}"#,
        )
        .unwrap();
        assert_eq!(keyed.path_repositories, ["../shared"]);
    }

    #[test]
    fn names_are_compared_lowercased() {
        let manifest = Manifest::parse(
            "composer.json",
            "",
            r#"{"name": "Acme/Shop", "require": {"Monolog/Monolog": "^3.0"}}"#,
        )
        .unwrap();
        assert_eq!(manifest.name.as_deref(), Some("acme/shop"));
        assert_eq!(manifest.require[0].name, "monolog/monolog");
    }
}
