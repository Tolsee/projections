//! Where a rules or rule tests file's findings are: a file's line and column,
//! from the interpreter's `Line N, column M: ` prefix or a JSON pointer's place.

use crate::runtime::InvalidRules;
use crate::verification::sarif::UNENFORCEABLE_RULES;
use projections_rules_yaml::Document;
use serde_json::{Value, json};

/// A place in a file: its repository-relative path and 1-based line and column.
pub(super) fn location(path: &str, (line, column): (usize, usize)) -> Value {
    json!({"path": path, "line": line, "column": column})
}

/// A rules or tests file, read for where its JSON pointers are.
pub(super) struct Positions(Option<Document>);

impl Positions {
    pub(super) fn read(text: Option<&str>) -> Self {
        Self(text.and_then(|text| projections_rules_yaml::parse(text).ok()))
    }

    pub(super) fn document(&self) -> Option<&Document> {
        self.0.as_ref()
    }

    /// The line and column of `pointer`, or of its nearest written ancestor (a case by its name); the file's start
    /// when nothing is.
    pub(super) fn at(&self, pointer: &str) -> (usize, usize) {
        let Some(document) = &self.0 else { return (1, 1) };
        let named = format!("{pointer}/name");
        let mut path = if document.positions.contains_key(&named) {
            named.as_str()
        } else {
            pointer
        };
        loop {
            if let Some(position) = document.positions.get(path) {
                return (position.line, position.column);
            }
            match path.rfind('/') {
                Some(index) => path = &path[..index],
                None => return (1, 1),
            }
        }
    }
}

/// A message's place when it begins `Line N, column M: `, and the rest of it.
fn split_located(message: &str) -> Option<((usize, usize), &str)> {
    let rest = message.strip_prefix("Line ")?;
    let (line, rest) = rest.split_once(", column ")?;
    let (column, text) = rest.split_once(": ")?;
    Some(((line.parse().ok()?, column.parse().ok()?), text))
}

/// The diagnostics of a file that doesn't load, each `{message, pointer, location}` in it.
pub(super) fn diagnostics(invalid: &InvalidRules, text: Option<&str>) -> Vec<Value> {
    let positions = Positions::read(text);
    invalid
        .diagnostics
        .iter()
        .map(|(message, pointer)| {
            let (place, message) = split_located(message).unwrap_or_else(|| (positions.at(pointer), message));
            json!({"message": message, "pointer": pointer, "location": location(&invalid.path, place)})
        })
        .collect()
}

/// A projection's rules that couldn't be enforced, as problems (`sarif::problems`' form): each diagnostic of a file
/// that doesn't load at its place, else the failure at the start of the rules file.
pub fn unenforceable(error: &anyhow::Error, path: &str, texts: &[(&str, &str)]) -> Vec<Value> {
    let problem = |message: String, location: Value| json!({"rule": UNENFORCEABLE_RULES.id, "level": "error", "message": message, "location": location});
    if let Some(invalid) = InvalidRules::of(error) {
        let text = texts.iter().find(|(file, _)| *file == invalid.path).map(|(_, text)| *text);
        return diagnostics(invalid, text)
            .into_iter()
            .map(|diagnostic| {
                let message = format!(
                    "{} is invalid: {}",
                    invalid.path,
                    diagnostic["message"].as_str().unwrap_or_default()
                );
                problem(message, diagnostic["location"].clone())
            })
            .collect();
    }
    vec![problem(
        format!("The rules couldn't be enforced: {error:#}"),
        location(path, (1, 1)),
    )]
}
