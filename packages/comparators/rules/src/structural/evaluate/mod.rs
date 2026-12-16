//! Evaluating rules against one extraction: what each rule selects, its
//! violations with their evidence, its coverage and its outcome.

mod completeness;
mod counts;
mod cycles;
mod must;
mod never;
mod only;
mod reads;
mod relations;
mod select;
mod values;

pub use completeness::Completeness;

use super::cel::{TableKeys, cel, root, run};
use super::model::*;
use cel::{Context, Value as Cel};
use projections_engine::utf16_cmp;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

/// The most violations one rule reports; more is an error, since a rule that
/// fires that often is almost certainly wrong.
pub const MAX_VIOLATIONS: usize = 10_000;

/// One violation: its keys, message and evidence.
#[derive(Clone, Debug)]
pub struct Violation {
    pub keys: Value,
    pub message: String,
    pub entities: Vec<String>,
    pub relationships: Vec<String>,
    /// The relationships' indexes, for an exception's `via`.
    pub indexes: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Violation,
    Inconclusive,
    Error,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Violation => "violation",
            Outcome::Inconclusive => "inconclusive",
            Outcome::Error => "error",
        }
    }
}

/// What evaluating one rule found.
#[derive(Debug)]
pub struct Evaluation {
    pub outcome: Outcome,
    /// What the rule reads that the extraction doesn't declare complete.
    pub gaps: Vec<String>,
    pub selected: usize,
    /// Judged items the rule did not report, for rule tests' witnesses.
    pub conforming: usize,
    /// Whether every entity selector the body names matched an entity.
    pub ends_matched: bool,
    pub violations: Vec<Violation>,
    /// Items whose `must` failed on data the extraction doesn't declare complete.
    pub inconclusive: usize,
    pub error: Option<String>,
}

/// An extraction prepared for evaluating one rules file.
pub struct Subject<'a> {
    file: &'a RulesFile,
    entities: &'a [Value],
    relationships: &'a [Value],
    index: HashMap<&'a str, usize>,
    entity_values: Vec<Cel>,
    /// What a generated message calls each entity: see [`entity_names`].
    names: Vec<String>,
    scope: Context<'static, 'static>,
    named_entities: RefCell<HashMap<String, Rc<Vec<bool>>>>,
    named_relationships: RefCell<HashMap<String, Rc<Vec<bool>>>>,
    pub completeness: Completeness,
    /// Each previous entity ID an item declares (`previousIds`, which a
    /// definition's `correspondence` sets), to the ID it has now.
    pub renames: HashMap<String, String>,
}

type Matched = Result<Rc<Vec<bool>>, String>;

fn code(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('`');
    for character in text.chars() {
        if character == '`' || character == '\\' {
            out.push('\\');
        }
        out.push(character);
    }
    out.push('`');
    out
}

/// A value as prose: a string as code, anything else as code of its JSON.
fn value_code(value: &Value) -> String {
    match value {
        Value::String(text) => code(text),
        other => code(&other.to_string()),
    }
}

fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// What generated messages call each entity: its label, as a person knows it, unless it could be mistaken for
/// another entity (another has the same label, or it is another's ID, which is what an entity without a label is
/// called), or it has none; then its ID, which is unique.
fn entity_names(entities: &[Value]) -> Vec<String> {
    fn label(entity: &Value) -> Option<&str> {
        entity["label"].as_str().map(str::trim).filter(|label| !label.is_empty())
    }
    fn id(entity: &Value) -> &str {
        entity["id"].as_str().unwrap_or_default()
    }
    let mut labels: HashMap<&str, usize> = HashMap::new();
    for label in entities.iter().filter_map(label) {
        *labels.entry(label).or_default() += 1;
    }
    let ids: BTreeSet<&str> = entities.iter().map(id).collect();
    entities
        .iter()
        .map(|entity| match label(entity) {
            Some(label) if labels[label] == 1 && (label == id(entity) || !ids.contains(label)) => label.to_owned(),
            _ => id(entity).to_owned(),
        })
        .collect()
}

impl<'a> Subject<'a> {
    pub fn new(file: &'a RulesFile, extraction: &'a Value, completeness: Completeness) -> Subject<'a> {
        let empty: &'a [Value] = &[];
        let entities = extraction["entities"].as_array().map_or(empty, Vec::as_slice);
        let relationships = extraction["relationships"].as_array().map_or(empty, Vec::as_slice);
        let index = entities
            .iter()
            .enumerate()
            .map(|(position, entity)| (entity["id"].as_str().unwrap_or_default(), position))
            .collect();
        let entity_values: Vec<Cel> = entities.iter().map(crate::value::item_to_cel).collect();
        let by_id: HashMap<String, Cel> = entities
            .iter()
            .zip(&entity_values)
            .map(|(entity, value)| (entity["id"].as_str().unwrap_or_default().to_owned(), value.clone()))
            .collect();
        let keys = Arc::new(TableKeys::new(&file.tables, entities));
        let scope = root(super::cel::environment(), Arc::new(by_id), &file.tables, keys, file.tokens.clone());
        let mut renames: HashMap<String, String> = HashMap::new();
        let mut ambiguous = Vec::new();
        for entity in entities {
            for previous in entity["previousIds"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let id = entity["id"].as_str().unwrap_or_default().to_owned();
                if renames.insert(previous.to_owned(), id).is_some() {
                    ambiguous.push(previous.to_owned());
                }
            }
        }
        for previous in ambiguous {
            renames.remove(&previous);
        }
        Subject {
            renames,
            file,
            entities,
            relationships,
            index,
            names: entity_names(entities),
            entity_values,
            scope,
            named_entities: RefCell::default(),
            named_relationships: RefCell::default(),
            completeness,
        }
    }
}

impl Subject<'_> {
    pub(super) fn entity_id(&self, index: usize) -> &str {
        self.entities[index]["id"].as_str().unwrap_or_default()
    }

    /// What a generated message calls an entity: its label, or its ID where labels collide ([`entity_names`]).
    pub(super) fn entity_name(&self, index: usize) -> &str {
        &self.names[index]
    }

    pub(super) fn ends(&self, relationship: &Value) -> Option<(usize, usize)> {
        let from = *self.index.get(relationship["from"].as_str()?)?;
        let to = *self.index.get(relationship["to"].as_str()?)?;
        Some((from, to))
    }

    /// Evaluates one rule.
    pub fn evaluate(&self, rule: &Rule) -> Evaluation {
        let gaps = self.completeness.gaps(&self.reads(rule));
        let mut evaluation = Evaluation {
            outcome: Outcome::Pass,
            gaps,
            selected: 0,
            conforming: 0,
            ends_matched: true,
            violations: Vec::new(),
            inconclusive: 0,
            error: None,
        };
        if let Err(error) = self.body(rule, &mut evaluation) {
            evaluation.outcome = Outcome::Error;
            evaluation.error = Some(error);
            evaluation.violations.clear();
            return evaluation;
        }
        if evaluation.violations.len() > MAX_VIOLATIONS {
            evaluation.outcome = Outcome::Error;
            evaluation.error = Some(format!(
                "The rule found more than {MAX_VIOLATIONS} violations; a rule that fires that often is almost certainly selecting the wrong items"
            ));
            evaluation.violations.clear();
            return evaluation;
        }
        evaluation.outcome = if !evaluation.violations.is_empty() {
            Outcome::Violation
        } else if !evaluation.gaps.is_empty() || evaluation.inconclusive > 0 {
            Outcome::Inconclusive
        } else {
            Outcome::Pass
        };
        evaluation
    }

    pub(super) fn relationship_id(&self, index: usize) -> String {
        self.relationships[index]["id"].as_str().unwrap_or_default().to_owned()
    }

    /// The selected relationships grouped by their ends, sorted by them.
    pub(super) fn pairs(&self, selected: &[bool]) -> Vec<((usize, usize), Vec<usize>)> {
        let mut pairs: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (index, relationship) in self.relationships.iter().enumerate() {
            if selected[index]
                && let Some(ends) = self.ends(relationship)
            {
                pairs.entry(ends).or_default().push(index);
            }
        }
        let mut pairs: Vec<_> = pairs.into_iter().collect();
        pairs.sort_by(|((a, b), _), ((c, d), _)| {
            utf16_cmp(self.entity_id(*a), self.entity_id(*c)).then_with(|| utf16_cmp(self.entity_id(*b), self.entity_id(*d)))
        });
        pairs
    }

    /// What relates `source` to `target` through the relationships at `indexes`, as a clause: `` `a` depends on `b` ``,
    /// with `suffix` after the target (`relations::clause`).
    pub(super) fn relation(&self, source: usize, target: usize, indexes: &[usize], suffix: &str) -> String {
        let kinds: BTreeSet<&str> = indexes
            .iter()
            .map(|&index| self.relationships[index]["kind"].as_str().unwrap_or_default())
            .collect();
        let kinds: Vec<&str> = kinds.into_iter().collect();
        relations::clause(&code(self.entity_name(source)), &code(self.entity_name(target)), &kinds, suffix)
    }

    /// One violation between a pair of entities. `path` is the entities from `source` to `target` a `never` rule
    /// found, which its own `message` reads as `path`.
    pub(super) fn pair_violation(
        &self,
        rule: &Rule,
        source: usize,
        target: usize,
        indexes: Vec<usize>,
        path: Option<&[usize]>,
        message: String,
    ) -> Result<Violation, String> {
        let from = self.entity_id(source).to_owned();
        let to = self.entity_id(target).to_owned();
        let keys = json!({"from": from, "to": to});
        let path = path.map(|path| crate::value::list(path.iter().map(|&node| self.entity_values[node].clone())));
        let mut variables = vec![("from", &self.entity_values[source]), ("to", &self.entity_values[target])];
        if let Some(path) = &path {
            variables.push(("path", path));
        }
        let message = self.custom_message(rule, &keys, &variables, message)?;
        Ok(Violation {
            keys,
            message,
            entities: if from == to { vec![from] } else { vec![from, to] },
            relationships: indexes.iter().map(|&index| self.relationship_id(index)).collect(),
            indexes,
        })
    }

    /// A rule's own `message`, when it has one, in place of the generated one.
    pub(super) fn custom_message(
        &self,
        rule: &Rule,
        keys: &Value,
        variables: &[(&str, &Cel)],
        generated: String,
    ) -> Result<String, String> {
        let Some(message) = &rule.message else {
            return Ok(generated);
        };
        if matches!(rule.body, Body::Must { .. }) {
            return Ok(generated);
        }
        let violation = cel(keys);
        let mut bound: Vec<(&str, &Cel)> = vec![("violation", &violation)];
        bound.extend_from_slice(variables);
        let nulls = Cel::Null;
        for name in ["item", "from", "to", "path"] {
            if !bound.iter().any(|(bound, _)| *bound == name) {
                bound.push((name, &nulls));
            }
        }
        match run(&self.scope, &bound, message)? {
            Cel::String(text) if text.trim().is_empty() => Err(format!("The rule's message `{}` returned an empty string", message.source)),
            Cel::String(text) => Ok(text.as_ref().clone()),
            other => Err(format!("The rule's message returned {:?}, not a string", other.type_of())),
        }
    }

    fn body(&self, rule: &Rule, evaluation: &mut Evaluation) -> Result<(), String> {
        match &rule.body {
            Body::Never { select, reach } => self.never(rule, select, reach, evaluation),
            Body::Only { scope, allow } => self.only(rule, scope, allow, evaluation),
            Body::Values { select, field, mode } => self.values(rule, select, field, mode, evaluation),
            Body::Must { select, expression } => self.must(rule, select, expression, evaluation),
            Body::NoCycles { select } => self.no_cycles(rule, select, evaluation),
            Body::SameValue { select, field } => self.same_value(rule, select, field, evaluation),
        }
    }
}
