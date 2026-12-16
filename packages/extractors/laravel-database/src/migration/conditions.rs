//! Conditions on what the schema has, and which `Schema` facade calls a chain is.

use super::*;
use crate::state::{Index, Table};

/// The parameters of each `Schema` condition, as Laravel's schema builder names them, for binding named arguments.
fn condition_params(method: &str) -> Option<&'static [&'static str]> {
    match method {
        "hastable" => Some(&["table"]),
        "hascolumn" => Some(&["table", "column"]),
        "hascolumns" => Some(&["table", "columns"]),
        "hasindex" => Some(&["table", "index", "type"]),
        _ => None,
    }
}

/// `Schema::hasIndex`: whether the table has an index of the name, or over exactly the columns, `index` gives, of the
/// type `kind` names when it names one. `None` when only the database knows the type.
fn has_index(table: &Table, index: &Literal, kind: Option<&str>) -> Option<bool> {
    let candidates: Vec<Option<bool>> = match index {
        Literal::Array(_) => {
            let columns = index.strings()?;
            let mut found: Vec<Option<bool>> = table
                .indexes
                .iter()
                .filter(|i| i.columns == columns)
                .map(|i| kind.map_or(Some(true), |kind| of_type(i, kind)))
                .collect();
            // A key Laravel makes of an auto-incrementing column is the table's primary key, as the database lists it.
            let implicit = !table.indexes.iter().any(|i| i.kind == "primary") && table.primary_key() == columns;
            if implicit && !columns.is_empty() {
                found.push(kind.map_or(Some(true), |kind| Some(matches!(kind, "primary" | "unique"))));
            }
            found
        }
        other => {
            let name = other.to_text()?;
            table
                .indexes
                .iter()
                .filter(|i| i.name.eq_ignore_ascii_case(&name))
                .map(|i| kind.map_or(Some(true), |kind| of_type(i, kind)))
                .collect()
        }
    };
    if candidates.contains(&Some(true)) {
        return Some(true);
    }
    match candidates.contains(&None) {
        true => None,
        false => Some(false),
    }
}

/// Whether an index is of the type `hasIndex`'s third argument names, as Laravel compares them: `primary` and `unique`
/// by what the key is (a primary key is unique), any other by the index's type: `fulltext`, `spatial`, or the
/// algorithm it was created with. `None` for an algorithm the migration leaves to the database.
fn of_type(index: &Index, kind: &str) -> Option<bool> {
    match kind {
        "primary" => Some(index.kind == "primary"),
        "unique" => Some(matches!(index.kind, "primary" | "unique")),
        "fulltext" | "spatial" => Some(index.kind == kind),
        algorithm => index
            .options
            .get("algorithm")
            .and_then(serde_json::Value::as_str)
            .map(|created| created.eq_ignore_ascii_case(algorithm)),
    }
}

impl Reader<'_> {
    /// Whether a condition holds, when it only asks what the schema has: `Schema::hasTable`, `hasColumn`,
    /// `hasColumns` and `hasIndex`, negated and combined with `!`, `&&` and `||`, and `true` and `false`. In a Blueprint
    /// callback that changes a table, `current` is that table as it was before the callback.
    pub fn condition(&self, state: &State, current: Option<&Table>, expr: &Expr) -> Option<bool> {
        match &expr.kind {
            ExprKind::Unary { op, operand } if op == "!" => self.condition(state, current, operand).map(|v| !v),
            ExprKind::Binary { op, left, right } => {
                let (left, right) = (self.condition(state, current, left), self.condition(state, current, right));
                match op.to_ascii_lowercase().as_str() {
                    "&&" | "and" => match (left, right) {
                        (Some(false), _) | (_, Some(false)) => Some(false),
                        (Some(true), Some(true)) => Some(true),
                        _ => None,
                    },
                    "||" | "or" => match (left, right) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    },
                    _ => None,
                }
            }
            ExprKind::Name(_) => match self.literal(expr)? {
                Literal::Bool(value) => Some(value),
                _ => None,
            },
            ExprKind::Call { .. } => {
                let chain = chain(expr)?;
                let (connection, link) = self.schema_call(&chain)?;
                let method = link.name.to_ascii_lowercase();
                let args = bind(link.args, condition_params(&method)?)?;
                let name = self.string(args[0])?;
                let table = match current {
                    Some(table) if table.connection == connection && table.name.eq_ignore_ascii_case(&name) => Some(table),
                    _ => state.table(&connection, &name),
                };
                match method.as_str() {
                    "hastable" => Some(table.is_some()),
                    "hascolumn" => {
                        let column = self.string(args[1])?;
                        Some(table.is_some_and(|t| t.column(&column).is_some()))
                    }
                    "hascolumns" => {
                        let columns = self.strings(args[1])?;
                        Some(table.is_some_and(|t| columns.iter().all(|c| t.column(c).is_some())))
                    }
                    _ => {
                        let index = self.literal(args[1]?)?;
                        let kind = match args[2] {
                            Some(kind) => Some(self.string(Some(kind))?.to_ascii_lowercase()),
                            None => None,
                        };
                        match table {
                            Some(table) => has_index(table, &index, kind.as_deref()),
                            None => Some(false),
                        }
                    }
                }
            }
            _ => None,
        }
    }

    /// The connection a `Schema` facade call is made on and its operation: `Schema::create(...)` or
    /// `Schema::connection('analytics')->create(...)`.
    pub(super) fn schema_call<'c>(
        &self,
        chain: &'c projections_extractor_php_support::Chain<'c>,
    ) -> Option<(String, projections_extractor_php_support::Link<'c>)> {
        let Root::Static(class) = chain.root else {
            return None;
        };
        if !self.names.is(class, SCHEMA) {
            return None;
        }
        match chain.links.as_slice() {
            [link] => Some((self.connection.clone(), *link)),
            [connection, link] if connection.name.eq_ignore_ascii_case("connection") => {
                let name = self.string(bind(connection.args, &["name"])?[0])?;
                Some((name, *link))
            }
            _ => None,
        }
    }
}
