//! `never`: no selected relationship, or no path of them.

use super::relations::explanation;
use super::{Evaluation, MAX_VIOLATIONS, Subject, code};
use crate::structural::model::*;
use projections_engine::utf16_cmp;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

impl Subject<'_> {
    pub(super) fn never(&self, rule: &Rule, select: &Selection, reach: &Reach, evaluation: &mut Evaluation) -> Result<(), String> {
        let (selected, from, to) = self.selection(select)?;
        evaluation.ends_matched = Self::ends_matched(&from, &to);
        match reach {
            Reach::Direct => {
                evaluation.selected = selected.iter().filter(|&&yes| yes).count();
                let pairs = self.pairs(&selected);
                for ((source, target), indexes) in pairs {
                    let message = self.never_message(rule, source, target, &indexes);
                    evaluation
                        .violations
                        .push(self.pair_violation(rule, source, target, indexes, Some(&[source, target]), message)?);
                }
            }
            Reach::Transitive => self.transitive(rule, select, from, to, evaluation)?,
        }
        Ok(())
    }

    /// A direct violation in words: what relates the pair, as people say it, then the rule's description, which says
    /// why it shouldn't: `` `web` depends on `billing` directly (web-skips-billing). The web app reaches billing only
    /// through the API. ``
    pub(super) fn never_message(&self, rule: &Rule, source: usize, target: usize, indexes: &[usize]) -> String {
        format!(
            "{} ({}). {}",
            self.relation(source, target, indexes, " directly"),
            rule.id,
            explanation(&rule.description)
        )
    }

    pub(super) fn transitive(
        &self,
        rule: &Rule,
        select: &Selection,
        from: Option<Rc<Vec<bool>>>,
        to: Option<Rc<Vec<bool>>>,
        evaluation: &mut Evaluation,
    ) -> Result<(), String> {
        let via = select.via.as_ref().map(|via| self.relationship_ref(via)).transpose()?;
        let mut adjacency: Vec<Vec<(usize, usize)>> = vec![Vec::new(); self.entities.len()];
        for (index, relationship) in self.relationships.iter().enumerate() {
            if via.as_ref().is_none_or(|via| via[index])
                && let Some((source, target)) = self.ends(relationship)
            {
                adjacency[source].push((target, index));
                evaluation.selected += 1;
            }
        }
        let mut sources: Vec<usize> = (0..self.entities.len())
            .filter(|&index| from.as_ref().is_none_or(|from| from[index]))
            .collect();
        sources.sort_by(|a, b| utf16_cmp(self.entity_id(*a), self.entity_id(*b)));
        for source in sources {
            // Breadth first, so each target's path is a shortest one.
            let mut previous: HashMap<usize, (usize, usize)> = HashMap::new();
            let mut queue = VecDeque::from([source]);
            let mut reached = Vec::new();
            while let Some(node) = queue.pop_front() {
                for &(next, relationship) in &adjacency[node] {
                    if previous.contains_key(&next) {
                        continue;
                    }
                    previous.insert(next, (node, relationship));
                    reached.push(next);
                    queue.push_back(next);
                }
            }
            reached.retain(|&target| to.as_ref().is_none_or(|to| to[target]));
            reached.sort_by(|a, b| utf16_cmp(self.entity_id(*a), self.entity_id(*b)));
            for target in reached {
                let mut path = Vec::new();
                let mut nodes = vec![target];
                let mut node = target;
                loop {
                    let (before, relationship) = previous[&node];
                    path.push(relationship);
                    node = before;
                    if node == source {
                        break;
                    }
                    nodes.push(node);
                }
                nodes.push(source);
                path.reverse();
                nodes.reverse();
                let hops: Vec<String> = nodes.iter().map(|&node| code(self.entity_name(node))).collect();
                let message = format!(
                    "{} reaches {} through {} ({}). {}",
                    code(self.entity_name(source)),
                    code(self.entity_name(target)),
                    hops.join(" → "),
                    rule.id,
                    explanation(&rule.description)
                );
                let mut violation = self.pair_violation(rule, source, target, path.clone(), Some(&nodes), message)?;
                let mut entities: Vec<String> = nodes.iter().map(|&node| self.entity_id(node).to_owned()).collect();
                entities.dedup();
                violation.entities = entities;
                evaluation.violations.push(violation);
                if evaluation.violations.len() > MAX_VIOLATIONS {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
