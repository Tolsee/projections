//! Workspace globs, as npm, pnpm, Yarn and Bun match them against package directories.
//!
//! A pattern matches a member's manifest rather than its directory, as pnpm matches it: pnpm appends
//! `/package.{json,yaml,json5}` to each pattern and globs for manifests
//! (<https://github.com/pnpm/pnpm/blob/v10.33.0/fs/find-packages/src/index.ts#L67-L73>), so `**` matches no directories
//! as well as any, and `dir/**` selects `dir` itself when it has a manifest. npm, Yarn classic and Bun select the same
//! directories. Yarn Berry globs for directories with fast-glob, which never yields the directory a pattern's walk
//! starts from, so there `dir/**` leaves `dir` out though `a/**/b/**` keeps `a/x/b`.

use crate::manager::Manager;
use anyhow::{Result, bail, ensure};
use projections_extractor_sdk::glob;
use regex::Regex;

/// The file a pattern is matched against in each directory.
const MANIFEST: &str = "package.json";

pub struct Selection {
    positive: Vec<Positive>,
    negative: Vec<Regex>,
    /// Negated patterns the package manager ignores.
    pub ignored: Vec<String>,
}

/// A pattern that selects directories, and the directory its walk starts from when the manager leaves that out.
struct Positive {
    manifests: Regex,
    unselected_base: Option<String>,
}

impl Selection {
    /// The directories `manager` selects with `patterns`. `!pattern` excludes directories under every manager but Yarn
    /// classic, which ignores it.
    pub fn new(patterns: &[String], manager: Manager) -> Result<Self> {
        let negation = manager != Manager::YarnClassic;
        let mut selection = Self {
            positive: vec![],
            negative: vec![],
            ignored: vec![],
        };
        for pattern in patterns {
            let (negated, body) = match pattern.strip_prefix('!') {
                Some(body) => (true, body),
                None => (false, pattern.as_str()),
            };
            if negated && !negation {
                selection.ignored.push(pattern.clone());
                continue;
            }
            for expanded in braces(body)? {
                let normalized = expanded.trim_start_matches("./").trim_end_matches('/').to_owned();
                ensure!(
                    !normalized.is_empty() && !normalized.starts_with('/') && !normalized.split('/').any(|s| s == ".."),
                    "Workspace pattern {pattern:?} must select directories inside the workspace"
                );
                ensure!(
                    !normalized.contains(['[', ']']) && !["+(", "@(", "!(", "?(", "*("].iter().any(|e| normalized.contains(e)),
                    "Workspace pattern {pattern:?} uses character classes or extended globs, which are not supported"
                );
                let manifests = glob(&format!("{normalized}/{MANIFEST}"))?;
                if negated {
                    selection.negative.push(manifests);
                } else {
                    let unselected_base = (manager == Manager::YarnBerry).then(|| static_base(&normalized)).flatten();
                    selection.positive.push(Positive {
                        manifests,
                        unselected_base,
                    });
                }
            }
        }
        Ok(selection)
    }

    pub fn matches(&self, directory: &str) -> bool {
        let manifest = format!("{directory}/{MANIFEST}");
        let selected = |p: &Positive| p.manifests.is_match(&manifest) && p.unselected_base.as_deref() != Some(directory);
        self.positive.iter().any(selected) && !self.negative.iter().any(|p| p.is_match(&manifest))
    }
}

/// The directories before a pattern's first wildcard segment (`dir` in `dir/**`), where a glob walk starts; `None` for
/// a pattern without wildcards, which names its directory, or one that starts with a wildcard.
fn static_base(pattern: &str) -> Option<String> {
    let segments: Vec<&str> = pattern.split('/').collect();
    let wildcard = segments.iter().position(|segment| segment.contains(['*', '?']))?;
    (wildcard > 0).then(|| segments[..wildcard].join("/"))
}

/// Expands `{a,b}` alternatives, including nested ones.
fn braces(pattern: &str) -> Result<Vec<String>> {
    let Some(open) = pattern.find('{') else {
        ensure!(!pattern.contains('}'), "Unbalanced braces in workspace pattern {pattern:?}");
        return Ok(vec![pattern.to_owned()]);
    };
    let mut depth = 0;
    let mut parts = vec![];
    let mut start = open + 1;
    for (i, c) in pattern[open..].char_indices().map(|(i, c)| (i + open, c)) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(&pattern[start..i]);
                    let (prefix, suffix) = (&pattern[..open], &pattern[i + 1..]);
                    let mut expanded = vec![];
                    for part in parts {
                        for inner in braces(&format!("{prefix}{part}{suffix}"))? {
                            expanded.push(inner);
                        }
                    }
                    return Ok(expanded);
                }
            }
            ',' if depth == 1 => {
                parts.push(&pattern[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    bail!("Unbalanced braces in workspace pattern {pattern:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn braces_expand_including_nested_alternatives() {
        assert_eq!(braces("a/{b,c}").unwrap(), ["a/b", "a/c"]);
        assert_eq!(braces("{a,b/{c,d}}/*").unwrap(), ["a/*", "b/c/*", "b/d/*"]);
        assert!(braces("a/{b").is_err());
    }

    #[test]
    fn negation_excludes_unless_the_manager_ignores_it() {
        let patterns = ["packages/*".to_owned(), "!packages/legacy".to_owned()];
        let npm = Selection::new(&patterns, Manager::Npm).unwrap();
        assert!(npm.matches("packages/api") && !npm.matches("packages/legacy"));
        let classic = Selection::new(&patterns, Manager::YarnClassic).unwrap();
        assert!(classic.matches("packages/legacy"));
        assert_eq!(classic.ignored, ["!packages/legacy"]);
        assert!(Selection::new(&["../x".to_owned()], Manager::Npm).is_err());
        assert!(Selection::new(&["packages/[ab]".to_owned()], Manager::Npm).is_err());
    }

    /// As each manager listed them for one workspace (`pnpm ls -r`, `npm pkg get name --workspaces`,
    /// `yarn workspaces info`, `yarn workspaces list`, `bun pm ls`).
    #[test]
    fn a_globstar_selects_the_directory_it_starts_at_except_under_yarn_berry() {
        let patterns = ["playground/**".to_owned(), "packages/**/__tests__/**".to_owned()];
        for manager in [Manager::Npm, Manager::Pnpm, Manager::YarnClassic, Manager::YarnBerry, Manager::Bun] {
            let selection = Selection::new(&patterns, manager).unwrap();
            assert!(selection.matches("playground/a"), "{manager:?}");
            assert!(selection.matches("packages/x/__tests__"), "{manager:?}");
            assert!(selection.matches("packages/x/__tests__/fixture"), "{manager:?}");
            assert!(!selection.matches("packages/x"), "{manager:?}");
            assert_eq!(selection.matches("playground"), manager != Manager::YarnBerry, "{manager:?}");
        }
        let named = Selection::new(&["docs".to_owned()], Manager::YarnBerry).unwrap();
        assert!(named.matches("docs"));
    }
}
