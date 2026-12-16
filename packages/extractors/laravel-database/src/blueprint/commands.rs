//! Blueprint commands other than columns: indexes and keys, foreign keys, and the drops and renames of columns, indexes and keys.

use super::*;

/// An index or key command: `primary`, `unique`, `index`, `fullText`, `spatialIndex` or `rawIndex`, with its columns, name and algorithm.
pub(super) fn index_command(reader: &Reader, table: &mut Table, method: &str, links: &[Link], origin: Origin) -> Result<(), String> {
    let first = links[0];
    let params: &[&str] = if method == "rawindex" {
        &["expression", "name"]
    } else {
        &["columns", "name", "algorithm"]
    };
    let Some(args) = bind(first.args, params) else {
        return Err("its arguments are spread".into());
    };
    let kind = match method {
        "fulltext" => "fulltext",
        "spatialindex" => "spatial",
        "rawindex" => "index",
        "primary" => "primary",
        "unique" => "unique",
        _ => "index",
    };
    let mut options = serde_json::Map::new();
    let columns = if method == "rawindex" {
        let Some(expression) = reader.string(args[0]) else {
            return Err("the index expression is computed".into());
        };
        options.insert("expression".into(), json!(expression));
        Vec::new()
    } else {
        let Some(columns) = reader.strings(args[0]) else {
            return Err("the indexed columns are computed".into());
        };
        columns
    };
    if let Some(algorithm) = args.get(2).copied().flatten() {
        match reader.string(Some(algorithm)) {
            Some(algorithm) => {
                options.insert("algorithm".into(), json!(algorithm));
            }
            None => return Err("the index algorithm is computed".into()),
        }
    }
    let name = match args[1] {
        Some(name) => match reader.string(Some(name)) {
            Some(name) => name,
            None => return Err("the index name is computed".into()),
        },
        None if method == "rawindex" => return Err("a raw index needs a name".into()),
        None => index_name(&table.name, &columns, if kind == "spatial" { "spatialindex" } else { kind }),
    };
    for link in &links[1..] {
        if let ("language", Some(language)) = (link.name, reader.string(link.args.first().map(|a| &a.value))) {
            options.insert("language".into(), json!(language));
        }
    }
    table.add_index(Index {
        kind,
        name,
        columns,
        options,
        origin,
    });
    Ok(())
}

/// `$table->foreign(...)` and the reference, table and actions chained after it.
pub(super) fn foreign_command(reader: &Reader, table: &mut Table, links: &[Link], origin: Origin) -> Result<(), String> {
    let first = links[0];
    let Some(args) = bind(first.args, &["columns", "name"]) else {
        return Err("its arguments are spread".into());
    };
    let Some(columns) = reader.strings(args[0]) else {
        return Err("the key's columns are computed".into());
    };
    let name = match args[1] {
        Some(name) => match reader.string(Some(name)) {
            Some(name) => name,
            None => return Err("the key's name is computed".into()),
        },
        None => index_name(&table.name, &columns, "foreign"),
    };
    let mut key = ForeignKey {
        name,
        columns,
        on: None,
        references: Vec::new(),
        on_delete: None,
        on_update: None,
        origin,
    };
    key_modifiers(reader, &mut key, &links[1..])?;
    table.add_foreign_key(key);
    Ok(())
}

/// A drop of an index or key, by name or by the columns Laravel names it after.
pub(super) fn drop_index_command(
    reader: &Reader,
    state: &mut State,
    table: &mut Table,
    method: &str,
    links: &[Link],
    origin: Origin,
) -> Result<(), String> {
    let first = links[0];
    let kind = match method {
        "dropprimary" => "primary",
        "dropunique" => "unique",
        "dropfulltext" => "fulltext",
        "dropspatialindex" => "spatialindex",
        "dropforeign" => "foreign",
        _ => "index",
    };
    let index = first.args.first().map(|a| &a.value);
    let name = match index.map(|i| reader.literal(i)) {
        None if kind == "primary" => {
            table.drop_primary();
            return Ok(());
        }
        Some(Some(literal @ Literal::Array(_))) => index_name(&table.name, &literal.strings().unwrap_or_default(), kind),
        Some(Some(literal)) => match literal.to_text() {
            Some(name) => name,
            None => return Err("the index name is computed".into()),
        },
        _ => return Err("the index name is computed".into()),
    };
    let dropped = if kind == "foreign" {
        table.drop_foreign_key(&name)
    } else if kind == "primary" {
        table.drop_primary()
    } else {
        table.drop_index(&name)
    };
    if !dropped {
        state.notes.push(format!(
            "{}:{} drops {name} from {}, which doesn't have it",
            origin.source, origin.line, table.name
        ));
    }
    Ok(())
}

/// `dropConstrainedForeignId`, `dropForeignIdFor` and `dropConstrainedForeignIdFor`: the column, and its key unless only the column goes.
pub(super) fn drop_foreign_id_command(
    reader: &Reader,
    state: &mut State,
    table: &mut Table,
    method: &str,
    links: &[Link],
    origin: Origin,
) -> Result<(), String> {
    let first = links[0];
    let column = if method == "dropconstrainedforeignid" {
        reader.string(first.args.first().map(|a| &a.value))
    } else {
        let args = bind(first.args, &["model", "column"]).unwrap_or_default();
        match args.get(1).copied().flatten() {
            Some(column) => reader.string(Some(column)),
            None => reader
                .string(args.first().copied().flatten())
                .map(|model| projections_extractor_php_support::laravel::model_foreign_key(&model)),
        }
    };
    let Some(column) = column else {
        return Err("the column name is computed".into());
    };
    if method != "dropforeignidfor" {
        table.drop_foreign_key(&index_name(&table.name, std::slice::from_ref(&column), "foreign"));
    }
    drop_columns(state, table, &[column], &origin);
    Ok(())
}

/// `dropColumn` with names or lists of them.
pub(super) fn drop_column_command(
    reader: &Reader,
    state: &mut State,
    table: &mut Table,
    links: &[Link],
    origin: Origin,
) -> Result<(), String> {
    let first = links[0];
    let mut names = Vec::new();
    for arg in first.args {
        match reader.strings(Some(&arg.value)) {
            Some(more) if !arg.spread => names.extend(more),
            _ => return Err("the column names are computed".into()),
        }
    }
    drop_columns(state, table, &names, &origin);
    Ok(())
}

/// `renameColumn`, and the keys that reference the column, on its table or another of its connection; and
/// `renameIndex`.
pub(super) fn rename_command(
    reader: &Reader,
    state: &mut State,
    table: &mut Table,
    method: &str,
    links: &[Link],
    origin: Origin,
) -> Result<(), String> {
    let first = links[0];
    let args = bind(first.args, &["from", "to"]).unwrap_or_default();
    let (Some(from), Some(to)) = (
        reader.string(args.first().copied().flatten()),
        reader.string(args.get(1).copied().flatten()),
    ) else {
        return Err("the names are computed".into());
    };
    let renamed = if method == "renamecolumn" {
        let renamed = table.rename_column(&from, &to);
        // An external table's columns aren't all known; keys to it still follow the rename.
        if renamed || table.external {
            state.rename_referenced(table, &from, &to);
        }
        renamed
    } else {
        match table.indexes.iter_mut().find(|i| i.name.eq_ignore_ascii_case(&from)) {
            Some(index) => {
                index.name = to;
                true
            }
            None => false,
        }
    };
    if !renamed {
        state.notes.push(format!(
            "{}:{} renames {from} in {}, which doesn't have it",
            origin.source, origin.line, table.name
        ));
    }
    Ok(())
}

/// `dropMorphs`: the relation's two columns and their index.
pub(super) fn drop_morphs_command(
    reader: &Reader,
    state: &mut State,
    table: &mut Table,
    links: &[Link],
    origin: Origin,
) -> Result<(), String> {
    let first = links[0];
    let args = bind(first.args, &["name", "indexName"]).unwrap_or_default();
    let Some(name) = reader.string(args.first().copied().flatten()) else {
        return Err("the relation name is computed".into());
    };
    let columns = vec![format!("{name}_type"), format!("{name}_id")];
    let index = reader
        .string(args.get(1).copied().flatten())
        .unwrap_or_else(|| index_name(&table.name, &columns, "index"));
    table.drop_index(&index);
    drop_columns(state, table, &columns, &origin);
    Ok(())
}

pub(super) fn drop_columns(state: &mut State, table: &mut Table, names: &[String], origin: &Origin) {
    for name in names {
        if !table.drop_column(name) && !table.external {
            state.notes.push(format!(
                "{}:{} drops column {name} from {}, which doesn't have it",
                origin.source, origin.line, table.name
            ));
        }
    }
}
