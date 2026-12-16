//! `only`: every relationship in scope matches an allowed form.

use super::relations::explanation;
use super::{Evaluation, Subject, Violation, code};
use crate::structural::model::*;
use projections_engine::utf16_cmp;
use serde_json::{Value, json};
use std::rc::Rc;

impl Subject<'_> {
    pub(super) fn only(&self, rule: &Rule, scope: &Selection, allow: &[Allow], evaluation: &mut Evaluation) -> Result<(), String> {
        let (selected, from, to) = self.selection(scope)?;
        evaluation.ends_matched = Self::ends_matched(&from, &to);
        let lookups: Vec<&Lookup> = allow
            .iter()
            .filter_map(|entry| match &entry.to {
                Some(Target::Lookup(lookup)) => Some(lookup),
                _ => None,
            })
            .collect();
        // Every source the scope selects is looked up, with or without relationships in scope.
        let mut outside = vec![false; self.entities.len()];
        let mut missing_rows = Vec::new();
        if !lookups.is_empty() {
            for index in 0..self.entities.len() {
                if !from.as_ref().is_none_or(|from| from[index]) {
                    continue;
                }
                let lacking: Vec<&&Lookup> = lookups.iter().filter(|lookup| self.row(lookup, index).is_none()).collect();
                if let Some(lookup) = lacking.iter().find(|lookup| lookup.missing == Missing::Violation) {
                    outside[index] = true;
                    missing_rows.push((index, *lookup));
                } else if !lacking.is_empty() {
                    outside[index] = true;
                }
            }
        }
        missing_rows.sort_by(|(a, _), (b, _)| utf16_cmp(self.entity_id(*a), self.entity_id(*b)));
        for (index, lookup) in missing_rows {
            evaluation.selected += 1;
            let table = self.file.table(&lookup.table).expect("resolved");
            let id = self.entity_id(index).to_owned();
            let key = match table.key.get(&self.entities[index]) {
                Some(Value::String(value)) => format!("`{}` {}", table.key.text, code(value)),
                _ => format!("no `{}`", table.key.text),
            };
            let keys = json!({"from": id});
            let message = format!(
                "{} ({key}) has no `{}` row ({}).",
                code(self.entity_name(index)),
                table.name,
                rule.id
            );
            let message = self.custom_message(rule, &keys, &[("from", &self.entity_values[index])], message)?;
            evaluation.violations.push(Violation {
                keys,
                message,
                entities: vec![id],
                relationships: Vec::new(),
                indexes: Vec::new(),
            });
        }
        let mut allowed_by: Vec<Option<Rc<Vec<bool>>>> = Vec::new();
        let mut targets: Vec<Option<Rc<Vec<bool>>>> = Vec::new();
        for entry in allow {
            allowed_by.push(entry.via.as_ref().map(|via| self.relationship_ref(via)).transpose()?);
            targets.push(match &entry.to {
                Some(Target::Entities(selector)) => Some(self.entity_ref(selector)?),
                _ => None,
            });
        }
        let mut disallowed = vec![false; self.relationships.len()];
        for (index, relationship) in self.relationships.iter().enumerate() {
            if !selected[index] {
                continue;
            }
            let (source, target) = self.ends(relationship).expect("selected relationships have ends");
            if outside[source] {
                continue;
            }
            evaluation.selected += 1;
            let permitted = allow.iter().enumerate().any(|(position, entry)| {
                allowed_by[position].as_ref().is_none_or(|via| via[index])
                    && match &entry.to {
                        None => true,
                        Some(Target::Entities(_)) => targets[position].as_ref().is_some_and(|to| to[target]),
                        Some(Target::Lookup(lookup)) => self.permits(lookup, source, target),
                    }
            });
            if permitted {
                evaluation.conforming += 1;
            } else {
                disallowed[index] = true;
            }
        }
        for ((source, target), indexes) in self.pairs(&disallowed) {
            let message = format!(
                "{}, a form no `allow` entry of {} permits. {}",
                self.relation(source, target, &indexes, ""),
                rule.id,
                explanation(&rule.description)
            );
            evaluation
                .violations
                .push(self.pair_violation(rule, source, target, indexes, None, message)?);
        }
        Ok(())
    }

    pub(super) fn row(&self, lookup: &Lookup, entity: usize) -> Option<&Row> {
        let table = self.file.table(&lookup.table)?;
        let key = table.key.get(&self.entities[entity])?.as_str()?;
        table.row(key)
    }

    /// Whether the source's row lists the target in one of the lookup's columns.
    pub(super) fn permits(&self, lookup: &Lookup, source: usize, target: usize) -> bool {
        let Some(row) = self.row(lookup, source) else { return false };
        let table = self.file.table(&lookup.table).expect("resolved");
        let Some(value) = table.key.get(&self.entities[target]).and_then(Value::as_str) else {
            return false;
        };
        lookup
            .columns
            .iter()
            .flat_map(|column| row.columns.get(column).into_iter().flatten())
            .any(|glob| glob.matches(value))
    }
}
