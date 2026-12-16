//! What gh-aw would say about a workflow's fields: the ones it doesn't know, in the workflow's front matter and every
//! file it imports, and the renamed ones.

use crate::fields;
use crate::imports::Import;
use crate::lock::finding;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// Fields gh-aw doesn't know, in the workflow's front matter and every file it
/// imports, and the findings for them and for renamed fields.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Diagnostics {
    /// Dotted paths; one an import declares is prefixed with the import's path and a colon.
    pub fields: Vec<String>,
    /// `{field, value, via?}`: each unknown field's value, so a change to it changes the workflow.
    pub values: Vec<Value>,
    /// One `unrecognized` finding per file with unknown fields, and one `deprecated` per renamed field ([`finding`]).
    pub findings: Vec<Value>,
}

/// Where fields come from (the workflow, or an import's path), its unknown fields and its renamed ones.
type Source<'a> = (Option<&'a str>, Vec<(String, Value)>, Vec<Value>);

/// The diagnostics of the front matter and its imports; `deprecated` gains the
/// imports' renamed fields, each with the import it is in as `via`.
pub fn diagnostics(front: &Map<String, Value>, imported: &[Import], deprecated: &mut Vec<Value>) -> Diagnostics {
    let mut result = Diagnostics {
        fields: vec![],
        values: vec![],
        findings: vec![],
    };
    let checked: Vec<&Import> = imported.iter().filter(|import| !import.agent).collect();
    let mut connected = BTreeSet::new();
    fields::connected(front, &mut connected);
    for import in &checked {
        if let Some(front) = &import.front {
            fields::connected(front, &mut connected);
        }
    }
    let mut sources: Vec<Source> = vec![(None, fields::unrecognized(front, &connected), std::mem::take(deprecated))];
    for import in checked {
        let Some(front) = &import.front else {
            continue;
        };
        sources.push((
            Some(import.path.as_str()),
            fields::unrecognized(front, &connected),
            import.deprecated.clone(),
        ));
    }
    for (via, unknown, renamed) in sources {
        let place = via.map(|via| format!(" in `{via}`")).unwrap_or_default();
        if !unknown.is_empty() {
            let names = unknown.iter().map(|(field, _)| format!("`{field}`")).collect::<Vec<_>>().join(", ");
            result.findings.push(finding(
                "unrecognized",
                format!(
                    "gh-aw `{}` doesn't know {names}{place}: a newer gh-aw's field, or one it rejects.",
                    fields::release()
                ),
            ));
        }
        for (field, value) in unknown {
            result
                .fields
                .push(via.map_or_else(|| field.clone(), |via| format!("{via}: {field}")));
            let mut entry = json!({"field": field, "value": value});
            if let Some(via) = via {
                entry["via"] = json!(via);
            }
            result.values.push(entry);
        }
        for mut entry in renamed {
            let (field, now, codemod) = (&entry["field"], &entry["now"], &entry["codemod"]);
            result.findings.push(finding(
                "deprecated",
                format!(
                    "`{}`{place} is now `{}`; `gh aw fix` moves it (`{}`).",
                    text(field),
                    text(now),
                    text(codemod)
                ),
            ));
            if let Some(via) = via {
                entry["via"] = json!(via);
            }
            deprecated.push(entry);
        }
    }
    result
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
