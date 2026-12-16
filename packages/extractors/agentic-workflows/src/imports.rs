//! What a workflow loads: the files it imports (transitively, as gh-aw
//! resolves them) and the skills it installs, each with the classes the
//! definition's `classes` input gives it, such as `guardrail`.

use crate::document::split;
use crate::fields;
use crate::hash::Read;
use crate::paths::{dir, resolve_import};
use anyhow::{Result, bail};
use projections_extractor_sdk::{glob, parse_yaml};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// The `classes` input: class name to the globs of import paths and skill references it covers.
#[derive(Debug, Clone, Default)]
pub struct Classes(Vec<(String, Vec<Regex>)>);

impl Classes {
    /// The classes `input` (`inputs.classes`) declares, each name to a glob or a list of globs; none without it.
    pub fn read(input: Option<&Value>) -> Result<Self> {
        let Some(input) = input.filter(|input| !input.is_null()) else {
            return Ok(Classes(vec![]));
        };
        let Some(classes) = input.as_object() else {
            bail!("inputs.classes must be an object of class name to globs")
        };
        let mut read = Vec::new();
        for (name, patterns) in classes {
            let patterns = match patterns {
                Value::String(pattern) => vec![pattern.clone()],
                other => projections_extractor_sdk::strings(other, &format!("inputs.classes.{name}"))?,
            };
            read.push((name.clone(), patterns.iter().map(|pattern| glob(pattern)).collect::<Result<_>>()?));
        }
        Ok(Classes(read))
    }

    /// The classes any of `names` (a path as written, as resolved, a skill reference) falls in, sorted.
    pub fn of(&self, names: &[&str]) -> Vec<String> {
        self.0
            .iter()
            .filter(|(_, patterns)| patterns.iter().any(|pattern| names.iter().any(|name| pattern.is_match(name))))
            .map(|(class, _)| class.clone())
            .collect()
    }
}

/// The imports `front` declares, as written: the list form, or `aw:` in the
/// object form, each a path or a `{path}` / `{uses}` object.
fn declared(front: &Map<String, Value>) -> Vec<String> {
    let items = match front.get("imports") {
        Some(Value::Array(items)) => items.clone(),
        Some(Value::Object(forms)) => forms.get("aw").and_then(Value::as_array).cloned().unwrap_or_default(),
        _ => vec![],
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::String(path) => Some(path.clone()),
            Value::Object(form) => form
                .get("path")
                .or_else(|| form.get("uses"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            _ => None,
        })
        .collect()
}

/// One file a workflow imports, directly or through another import.
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    /// The path as written, without an optional import's `?`.
    pub path: String,
    /// Where it resolves in the project ([`crate::resolve_import`]), if it does: `None` for one gh-aw rejects, such as
    /// one leaving the `.github` folder.
    pub resolved: Option<String>,
    /// Whether the revision has it: an import from another repository, which gh-aw fetches when it compiles, isn't.
    pub found: bool,
    /// The classes the definition's `classes` input gives it, sorted.
    pub classes: Vec<String>,
    /// The import that imports it, as written, when it isn't the workflow's own.
    pub via: Option<String>,
    /// Whether it is a custom agent file (`.github/agents/*.md`), which follows Copilot's agent format rather than
    /// gh-aw's schema.
    pub agent: bool,
    /// Its front matter, renames applied, for merging into the workflow's; `None` when it isn't read.
    pub front: Option<Map<String, Value>>,
    /// The renamed fields it uses ([`crate::migrate`]).
    pub deprecated: Vec<Value>,
}

impl Import {
    /// The import as extraction data: `{path, classes, found, agent?, resolved?, via?}`.
    pub fn data(&self) -> Value {
        let mut entry = json!({"path": self.path, "classes": self.classes, "found": self.found});
        if self.agent {
            entry["agent"] = json!(true);
        }
        if let Some(resolved) = &self.resolved {
            entry["resolved"] = json!(resolved);
        }
        if let Some(via) = &self.via {
            entry["via"] = json!(via);
        }
        entry
    }
}

/// Every import of the workflow at `path`, depth first, each file once; one
/// that is missing (or in another repository, which gh-aw fetches when it
/// compiles) is listed without front matter.
pub fn imports(path: &str, front: &Map<String, Value>, classes: &Classes, read: Read) -> Vec<Import> {
    let mut found = Vec::new();
    let mut visited = BTreeSet::new();
    let root = dir(path);
    let walk = Walk {
        root: &root,
        classes,
        read,
    };
    walk.visit(front, &root, None, &mut visited, &mut found);
    found
}

/// What every step of an import walk shares: the workflow's directory, the classes and how files are read.
struct Walk<'a> {
    root: &'a str,
    classes: &'a Classes,
    read: Read<'a>,
}

impl Walk<'_> {
    fn visit(&self, front: &Map<String, Value>, base: &str, via: Option<&str>, visited: &mut BTreeSet<String>, found: &mut Vec<Import>) {
        for written in declared(front) {
            let path = written.trim_end_matches('?');
            let resolved = resolve_import(path, base, self.root).ok();
            if !visited.insert(resolved.clone().unwrap_or_else(|| written.clone())) {
                continue;
            }
            let imported = resolved.as_deref().and_then(self.read).and_then(|content| split(&content).ok());
            let mut front = imported
                .as_ref()
                .and_then(|document| parse_yaml(&document.front, path).ok())
                .and_then(|value| match value {
                    Value::Object(front) => Some(front),
                    Value::Null => Some(Map::new()),
                    _ => None,
                });
            // gh-aw doesn't validate custom agent files against its schema: they follow Copilot's agent format.
            let agent = resolved.as_deref().is_some_and(custom_agent);
            let deprecated = front.as_mut().filter(|_| !agent).map(fields::migrate).unwrap_or_default();
            let names: Vec<&str> = [Some(path), resolved.as_deref()].into_iter().flatten().collect();
            let nested = front.clone();
            found.push(Import {
                path: path.to_owned(),
                resolved: resolved.clone(),
                found: imported.is_some(),
                classes: self.classes.of(&names),
                via: via.map(str::to_owned),
                agent,
                front,
                deprecated,
            });
            if let (Some(nested), Some(resolved)) = (nested, resolved) {
                self.visit(&nested, &dir(&resolved), Some(path), visited, found);
            }
        }
    }
}

/// Whether a resolved path is a custom agent file (`.github/agents/*.md`), as gh-aw decides.
fn custom_agent(path: &str) -> bool {
    path.contains(".github/agents/") && path.to_lowercase().ends_with(".md")
}

/// A skill a workflow installs.
#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    /// The reference as written, with its `@ref` pin.
    pub reference: String,
    /// The reference without its `@ref`, which stays the same when a pin moves.
    pub name: String,
    /// The classes the definition's `classes` input gives it, matching either, sorted.
    pub classes: Vec<String>,
}

impl Skill {
    /// The skill as extraction data: `{ref, name, classes}`.
    pub fn data(&self) -> Value {
        json!({"ref": self.reference, "name": self.name, "classes": self.classes})
    }
}

/// The skills the workflow installs, in the order written.
pub fn skills(front: &Map<String, Value>, classes: &Classes) -> Vec<Skill> {
    front
        .get("skills")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|skill| skill.as_str().or_else(|| skill.get("skill").and_then(Value::as_str)))
        .map(|reference| {
            let bare = reference.split_once('@').map_or(reference, |(path, _)| path);
            Skill {
                reference: reference.to_owned(),
                name: bare.to_owned(),
                classes: classes.of(&[reference, bare]),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_resolve_nest_and_take_classes() {
        let classes = Classes::read(Some(
            &json!({"guardrail": [".github/workflows/shared/check-*.md", "skills/check-*"]}),
        ))
        .unwrap();
        let read = |path: &str| match path {
            ".github/workflows/shared/check-style.md" => Some("---\nimports:\n  - common.md\n---\n".to_owned()),
            ".github/workflows/shared/common.md" => Some("---\nnetwork: defaults\n---\n".to_owned()),
            _ => None,
        };
        let front =
            json!({"imports": ["shared/check-style.md", "owner/repo/x.md@v1"], "skills": ["skills/check-lint", {"skill": "o/r/s@abc"}]});
        let found = imports(".github/workflows/lab.md", front.as_object().unwrap(), &classes, &read);
        let entries: Vec<Value> = found.iter().map(Import::data).collect();
        assert_eq!(entries[0]["classes"], json!(["guardrail"]));
        assert_eq!(entries[1]["path"], "common.md");
        assert_eq!(entries[1]["via"], "shared/check-style.md");
        assert_eq!(entries[2]["found"], false);
        assert_eq!(
            skills(front.as_object().unwrap(), &classes)
                .iter()
                .map(Skill::data)
                .collect::<Vec<_>>(),
            vec![
                json!({"ref": "skills/check-lint", "name": "skills/check-lint", "classes": ["guardrail"]}),
                json!({"ref": "o/r/s@abc", "name": "o/r/s", "classes": []})
            ]
        );
    }
}
