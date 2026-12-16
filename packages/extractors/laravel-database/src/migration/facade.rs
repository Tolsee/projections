//! The `Schema` facade's operations: creating, changing, dropping and renaming tables.

use super::*;

impl Reader<'_> {
    pub(super) fn schema(&mut self, state: &mut State, connection: &str, link: projections_extractor_php_support::Link, expr: &Expr) {
        let origin = self.origin(expr.line);
        let method = link.name.to_ascii_lowercase();
        match method.as_str() {
            "create" | "table" => {
                let Some(args) = bind(link.args, &["table", "callback"]) else {
                    return self.unresolved(state, expr, "its arguments are spread");
                };
                let Some(name) = self.string(args[0]) else {
                    return self.unresolved(state, expr, "the table name is computed");
                };
                let Some((function, Some(variable))) = Self::callback(args[1]) else {
                    return self.unresolved(state, expr, "the Blueprint callback isn't a closure");
                };
                blueprint::apply(self, state, connection, &name, method == "create", function, variable, &origin);
            }
            "drop" | "dropifexists" => match self.string(bind(link.args, &["table"]).and_then(|a| a[0])) {
                Some(name) => state.drop(connection, &name, method == "dropifexists", &origin),
                None => self.unresolved(state, expr, "the table name is computed"),
            },
            "rename" => {
                let args = bind(link.args, &["from", "to"]).unwrap_or_default();
                match (
                    self.string(args.first().copied().flatten()),
                    self.string(args.get(1).copied().flatten()),
                ) {
                    (Some(from), Some(to)) => state.rename(connection, &from, &to, &origin),
                    _ => self.unresolved(state, expr, "the table name is computed"),
                }
            }
            "dropcolumns" => {
                let args = bind(link.args, &["table", "columns"]).unwrap_or_default();
                match (
                    self.string(args.first().copied().flatten()),
                    self.strings(args.get(1).copied().flatten()),
                ) {
                    (Some(name), Some(columns)) => {
                        let table = state.table_for_change(connection, &name, &origin);
                        for column in columns {
                            table.drop_column(&column);
                        }
                    }
                    _ => self.unresolved(state, expr, "the table or column names are computed"),
                }
            }
            "withoutforeignkeyconstraints" => match Self::callback(link.args.first().map(|a| &a.value)) {
                // A `return` in the callback ends only the callback.
                Some((function, _)) => {
                    self.run(state, &function.body);
                }
                None => self.unresolved(state, expr, "the callback isn't a closure"),
            },
            "defaultstringlength" => match self.string(link.args.first().map(|a| &a.value)).and_then(|l| l.parse().ok()) {
                Some(length) => state.string_length = Some(length),
                None => self.unresolved(state, expr, "the length is computed"),
            },
            "disableforeignkeyconstraints"
            | "enableforeignkeyconstraints"
            | "hastable"
            | "hascolumn"
            | "hascolumns"
            | "hasindex"
            | "getcolumns"
            | "getcolumnlisting"
            | "getindexes"
            | "gettables" => {}
            _ => self.unresolved(state, expr, "a Schema builder method Projections doesn't apply"),
        }
    }
}
