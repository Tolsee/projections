//! A `composer.lock`: every package Composer resolved for a project, read from its `packages` (what `require` needs)
//! and `packages-dev` (what only `require-dev` needs).

use crate::manifest::{Requirement, requirements};
use anyhow::{Context as _, Result, bail};
use projections_extractor_sdk::{KeyLines, json_pointer, parse_json, without_bom};
use serde_json::{Value, json};

/// The lockfile Composer writes beside a `composer.json`.
pub const LOCKFILE: &str = "composer.lock";

/// The lockfile's lists of packages, and whether each holds development-only ones.
const SECTIONS: [(&str, bool); 2] = [("packages", false), ("packages-dev", true)];

/// A `dist` type that installs a package from a local directory: a path repository's.
const PATH_DIST: &str = "path";

/// One locked package.
pub struct Locked {
    /// Lowercased, as Composer compares package names.
    pub name: String,
    /// Its locked version (`3.8.1`, `dev-main`).
    pub version: String,
    /// Its `require`, `replace` and `provide`, each in name order.
    pub require: Vec<Requirement>,
    pub replace: Vec<Requirement>,
    pub provide: Vec<Requirement>,
    /// Locked from `packages-dev`: only development requirements need it.
    pub dev: bool,
    /// Where it comes from: its `source` URL, else its `dist` URL.
    pub source: Option<String>,
    /// The commit (or other reference) its source or dist pins, which moves without the version for a branch.
    pub reference: Option<String>,
    /// A path repository's directory, relative to the lockfile's (its `dist.url` when `dist.type` is `path`).
    pub path: Option<String>,
    /// The line of its `name`, for evidence.
    pub line: Option<usize>,
}

/// A `composer.lock`.
pub struct Lockfile {
    /// The file, as the extractor's context names it.
    pub path: String,
    /// Every locked package, `packages` first, in the lockfile's order.
    pub packages: Vec<Locked>,
}

impl Lockfile {
    /// Reads `source`, the lockfile at `path`. An entry without a name or a version fails.
    pub fn parse(path: &str, source: &str) -> Result<Self> {
        let source = without_bom(source);
        let value = parse_json(source).with_context(|| format!("{path} is not JSON"))?;
        if !value.is_object() {
            bail!("{path} is not a JSON object");
        }
        let lines = KeyLines::json(source);
        let mut packages = vec![];
        for (section, dev) in SECTIONS {
            for (index, package) in value[section].as_array().into_iter().flatten().enumerate() {
                let (Some(name), Some(version)) = (package["name"].as_str(), package["version"].as_str()) else {
                    bail!("{path}: an entry of {section} has no name or version");
                };
                let path = (package["dist"]["type"] == PATH_DIST)
                    .then(|| package["dist"]["url"].as_str().map(str::to_owned))
                    .flatten();
                packages.push(Locked {
                    name: name.to_lowercase(),
                    version: version.to_owned(),
                    require: requirements(package.get("require")),
                    replace: requirements(package.get("replace")),
                    provide: requirements(package.get("provide")),
                    dev,
                    source: ["source", "dist"]
                        .iter()
                        .find_map(|field| package[field]["url"].as_str().filter(|_| path.is_none()))
                        .map(str::to_owned),
                    reference: ["source", "dist"]
                        .iter()
                        .find_map(|field| package[field]["reference"].as_str().filter(|reference| !reference.is_empty()))
                        .map(str::to_owned),
                    path,
                    line: lines.line(&json_pointer(&[section, &index.to_string(), "name"])),
                });
            }
        }
        Ok(Self {
            path: path.to_owned(),
            packages,
        })
    }

    /// The lockfile as evidence, at `line` when known.
    pub fn evidence(&self, line: Option<usize>) -> Value {
        let mut evidence = json!({"kind": "lockfile", "source": self.path});
        if let Some(line) = line {
            evidence["location"] = json!({"line": line});
        }
        evidence
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_sections_with_sources_references_and_path_packages() {
        let lockfile = Lockfile::parse(
            "composer.lock",
            r#"{
  "packages": [
    {
      "name": "Monolog/Monolog",
      "version": "3.8.1",
      "source": {"type": "git", "url": "https://github.com/Seldaek/monolog.git", "reference": "aef6ee73"},
      "dist": {"type": "zip", "url": "https://api.github.com/repos/Seldaek/monolog/zipball/aef6ee73", "reference": "aef6ee73"},
      "require": {"php": ">=8.1", "psr/log": "^2.0 || ^3.0"},
      "provide": {"psr/log-implementation": "3.0.0"}
    },
    {"name": "acme/billing", "version": "dev-main", "dist": {"type": "path", "url": "packages/billing", "reference": "0a1b"}}
  ],
  "packages-dev": [{"name": "phpunit/phpunit", "version": "11.5.2", "dist": {"type": "zip", "url": "https://example.com/phpunit.zip"}}]
}"#,
        )
        .unwrap();
        let [monolog, billing, phpunit] = &lockfile.packages[..] else {
            panic!("three packages");
        };
        assert_eq!(monolog.name, "monolog/monolog");
        assert_eq!(monolog.source.as_deref(), Some("https://github.com/Seldaek/monolog.git"));
        assert_eq!(monolog.reference.as_deref(), Some("aef6ee73"));
        assert_eq!(monolog.provide[0].name, "psr/log-implementation");
        assert_eq!(monolog.line, Some(4));
        assert_eq!(
            (billing.path.as_deref(), billing.source.as_deref()),
            (Some("packages/billing"), None)
        );
        assert!(!monolog.dev && phpunit.dev);
        assert_eq!(phpunit.reference, None);
    }
}
