//! Column definitions: a column method's arguments, the modifiers chained after it, and the indexes and foreign key they add.

use super::*;

pub(super) fn column(
    reader: &mut Reader,
    state: &mut State,
    table: &mut Table,
    links: &[Link],
    params: &[&str],
    expr: &Expr,
    origin: &Origin,
) {
    let first = links[0];
    let method = first.name.to_ascii_lowercase();
    let Some(bound) = bind(first.args, params) else {
        return reader.unresolved(state, expr, "its arguments are spread or misnamed");
    };
    let mut args = Vec::new();
    for value in &bound {
        match argument(reader, *value) {
            Ok(arg) => args.push(arg),
            Err(reason) => return reader.unresolved(state, expr, &reason),
        }
    }
    let length = state.string_length.unwrap_or(columns::STRING_LENGTH);
    let added = match columns::added(&method, &args, length, origin) {
        Ok(added) => added,
        Err(reason) => return reader.unresolved(state, expr, &reason),
    };
    let mut added_columns = added.columns;
    let mut change = false;
    let mut after = None;
    let mut first_position = false;
    let mut indexes: Vec<(&'static str, Option<String>)> = Vec::new();
    let mut key: Option<ForeignKey> = None;
    let table_name = table.name.clone();
    let name = added_columns.last().map(|c| c.name.clone()).unwrap_or_default();
    for link in &links[1..] {
        let modifier = link.name.to_ascii_lowercase();
        let value = link.args.first().map(|a| &a.value);
        let each = |columns: &mut Vec<Column>, f: &dyn Fn(&mut Column)| columns.iter_mut().for_each(f);
        let flag = || value.is_none_or(|v| reader.literal(v) != Some(Literal::Bool(false)));
        // A foreign key's own modifiers follow the call that made it.
        if let Some(key) = key.as_mut()
            && key_modifiers(reader, key, std::slice::from_ref(link)).is_ok()
        {
            continue;
        }
        match modifier.as_str() {
            "nullable" => {
                let nullable = flag();
                each(&mut added_columns, &|c| c.nullable = nullable);
            }
            "default" => {
                let Some(value) = value else { continue };
                let (default, expression) = default_value(reader, value);
                each(&mut added_columns, &|c| {
                    c.default = Some(default.clone());
                    if expression {
                        c.options.insert("defaultExpression".into(), json!(true));
                    }
                });
            }
            "unsigned" => each(&mut added_columns, &|c| c.unsigned = true),
            "autoincrement" => each(&mut added_columns, &|c| c.auto_increment = true),
            "usecurrent" => each(&mut added_columns, &|c| {
                c.default = Some(json!("CURRENT_TIMESTAMP"));
                c.options.insert("defaultExpression".into(), json!(true));
            }),
            "usecurrentonupdate" => each(&mut added_columns, &|c| {
                c.options.insert("onUpdate".into(), json!("CURRENT_TIMESTAMP"));
            }),
            "change" => change = true,
            "after" => after = reader.string(value),
            "first" => first_position = true,
            "primary" | "unique" | "index" | "fulltext" | "spatialindex" => {
                if !flag() {
                    continue;
                }
                let kind = match modifier.as_str() {
                    "spatialindex" => "spatial",
                    "primary" => "primary",
                    "unique" => "unique",
                    "fulltext" => "fulltext",
                    _ => "index",
                };
                let name = value.and_then(|v| match reader.literal(v) {
                    Some(Literal::String(name)) => Some(name),
                    _ => None,
                });
                indexes.push((kind, name));
            }
            "comment" | "charset" | "collation" | "virtualas" | "storedas" | "generatedas" | "from" | "startingvalue" | "srid" => {
                let option = match modifier.as_str() {
                    "virtualas" => "virtualAs",
                    "storedas" => "storedAs",
                    "generatedas" => "generatedAs",
                    "startingvalue" => "from",
                    other => other,
                };
                let shown = value.map(|v| reader.string(Some(v)).unwrap_or_else(|| reader.text(v)));
                each(&mut added_columns, &|c| {
                    c.options.insert(option.into(), json!(shown));
                });
            }
            "invisible" | "always" | "persisted" => each(&mut added_columns, &|c| {
                c.options.insert(modifier.clone(), json!(true));
            }),
            "type" => match reader.string(value) {
                Some(kind) => each(&mut added_columns, &|c| {
                    c.kind = kind.clone();
                    c.arguments.clear();
                }),
                None => reader.unresolved(state, link.expr, "the column type is computed"),
            },
            "constrained" if added.foreign_id => {
                let args = bind(link.args, &["table", "column", "indexName"]).unwrap_or_default();
                let references = reader.string(args.get(1).copied().flatten()).unwrap_or_else(|| "id".into());
                let on = match args.first().copied().flatten() {
                    Some(on) => match reader.string(Some(on)) {
                        Some(on) => on,
                        None => {
                            reader.unresolved(state, link.expr, "the referenced table is computed");
                            continue;
                        }
                    },
                    None => added.model_table.clone().unwrap_or_else(|| constrained_table(&name, &references)),
                };
                let key_name = reader
                    .string(args.get(2).copied().flatten())
                    .unwrap_or_else(|| index_name(&table_name, std::slice::from_ref(&name), "foreign"));
                key = Some(ForeignKey {
                    name: key_name,
                    columns: vec![name.clone()],
                    on: Some(on),
                    references: vec![references],
                    on_delete: None,
                    on_update: None,
                    origin: origin.clone(),
                });
            }
            "references" if added.foreign_id => {
                let mut made = ForeignKey {
                    name: index_name(&table_name, std::slice::from_ref(&name), "foreign"),
                    columns: vec![name.clone()],
                    on: None,
                    references: Vec::new(),
                    on_delete: None,
                    on_update: None,
                    origin: origin.clone(),
                };
                match key_modifiers(reader, &mut made, std::slice::from_ref(link)) {
                    Ok(()) => key = Some(made),
                    Err(reason) => reader.unresolved(state, link.expr, &reason),
                }
            }
            _ => reader.unresolved(state, link.expr, "a column modifier Projections doesn't apply"),
        }
    }
    let index_columns: Vec<String> = match &added.index {
        Some((columns, _)) => columns.clone(),
        None => vec![name.clone()],
    };
    for column in added_columns {
        if change {
            match table.column_mut(&column.name) {
                Some(existing) => {
                    *existing = column;
                }
                None => {
                    state.notes.push(format!(
                        "{}:{} changes column {} of {}, which doesn't have it",
                        origin.source, origin.line, column.name, table.name
                    ));
                    table.add_column(column, after.as_deref(), first_position);
                }
            }
        } else {
            let placed = after.clone();
            table.add_column(column.clone(), placed.as_deref(), first_position);
            // Columns added together stay in order after the first.
            if after.is_some() {
                after = Some(column.name);
            }
        }
    }
    if let Some((columns, name)) = added.index {
        let name = name.unwrap_or_else(|| index_name(&table.name, &columns, "index"));
        table.add_index(Index {
            kind: "index",
            name,
            columns,
            options: serde_json::Map::new(),
            origin: origin.clone(),
        });
    }
    for (kind, name) in indexes {
        let suffix = if kind == "spatial" { "spatialindex" } else { kind };
        let name = name.unwrap_or_else(|| index_name(&table.name, &index_columns, suffix));
        table.add_index(Index {
            kind,
            name,
            columns: index_columns.clone(),
            options: serde_json::Map::new(),
            origin: origin.clone(),
        });
    }
    if let Some(key) = key {
        table.add_foreign_key(key);
    }
}

/// Applies a foreign key's chained calls: `references`, `on`, `onDelete`, `cascadeOnDelete` and the like.
pub(super) fn key_modifiers(reader: &Reader, key: &mut ForeignKey, links: &[Link]) -> Result<(), String> {
    for link in links {
        let value = || reader.string(link.args.first().map(|a| &a.value));
        match link.name.to_ascii_lowercase().as_str() {
            "references" => {
                key.references = reader
                    .strings(link.args.first().map(|a| &a.value))
                    .ok_or("the referenced columns are computed")?
            }
            "on" => key.on = Some(value().ok_or("the referenced table is computed")?),
            "ondelete" => key.on_delete = Some(value().ok_or("the delete action is computed")?),
            "onupdate" => key.on_update = Some(value().ok_or("the update action is computed")?),
            "cascadeondelete" => key.on_delete = Some("cascade".into()),
            "restrictondelete" => key.on_delete = Some("restrict".into()),
            "nullondelete" => key.on_delete = Some("set null".into()),
            "noactionondelete" => key.on_delete = Some("no action".into()),
            "cascadeonupdate" => key.on_update = Some("cascade".into()),
            "restrictonupdate" => key.on_update = Some("restrict".into()),
            "nullonupdate" => key.on_update = Some("set null".into()),
            "noactiononupdate" => key.on_update = Some("no action".into()),
            "deferrable" | "initiallyimmediate" | "notinitiallyimmediate" | "lock" => {}
            other => return Err(format!("{other} isn't a foreign key modifier Projections applies")),
        }
    }
    Ok(())
}

/// The table a foreign ID's `constrained()` references by default: the model's for `foreignIdFor`, else the column's
/// name before `_<column>`, pluralized (`user_id` references `users`).
pub(super) fn constrained_table(column: &str, references: &str) -> String {
    let base = column.strip_suffix(&format!("_{references}")).unwrap_or(column);
    plural(base)
}

/// An argument as a column method reads it.
pub(super) fn argument(reader: &Reader, expr: Option<&Expr>) -> Result<Arg, String> {
    let Some(expr) = expr else {
        return Ok(Arg::Absent);
    };
    match reader.literal(expr) {
        Some(Literal::Bool(value)) => Ok(Arg::Bool(value)),
        Some(Literal::Null) => Ok(Arg::Absent),
        Some(literal @ Literal::Array(_)) => literal.strings().map(Arg::Texts).ok_or_else(|| "an argument is computed".into()),
        Some(literal) => literal.to_text().map(Arg::Text).ok_or_else(|| "an argument is computed".into()),
        None => Err("an argument is computed".into()),
    }
}

/// A column default: a literal value, or a raw expression's SQL (`DB::raw('CURRENT_TIMESTAMP')`), or the expression
/// as written (an enum case).
pub(super) fn default_value(reader: &Reader, expr: &Expr) -> (Value, bool) {
    if let Some(literal) = reader.literal(expr) {
        return (json_value(&literal), false);
    }
    let raw = match &expr.kind {
        ExprKind::Call { args, .. } | ExprKind::New { args, .. }
            if reader.text(expr).starts_with("DB::raw") || reader.text(expr).starts_with("new Expression") =>
        {
            args.first().and_then(|a| reader.string(Some(&a.value)))
        }
        _ => None,
    };
    (json!(raw.unwrap_or_else(|| reader.text(expr))), true)
}

pub(super) fn json_value(literal: &Literal) -> Value {
    match literal {
        Literal::String(value) => json!(value),
        Literal::Number(number) => number
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| number.parse::<f64>().map(Value::from))
            .unwrap_or_else(|_| json!(number)),
        Literal::Bool(value) => json!(value),
        Literal::Null => Value::Null,
        Literal::Array(_) => json!(literal.display()),
    }
}
