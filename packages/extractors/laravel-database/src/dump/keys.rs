//! Table constraints and MySQL's index items: primary keys, unique keys, indexes and foreign keys.

use super::*;

/// Why a table constraint isn't read: a `CHECK`, an `EXCLUDE` or one Projections can't parse.
pub(super) const UNREAD_CONSTRAINT: &str = "a table constraint Projections doesn't read";
/// Why a foreign key isn't read: the table it references is another schema's, which isn't shown.
const OTHER_SCHEMA_REFERENCE: &str = "a foreign key to a table in a schema other than the dump's default, which Projections doesn't show";

/// What an item of `CREATE TABLE`'s definition, or `ALTER TABLE ... ADD`'s, is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    /// A key or index, added to the table.
    Added,
    /// A constraint not read, with why.
    Unread(&'static str),
    /// Not a constraint: a column's definition.
    Column,
}

/// The kind of index or key a table constraint or MySQL index item's first word makes.
fn index_kind(first: &Token) -> Option<&'static str> {
    const KINDS: [(&str, &str); 6] = [
        ("PRIMARY", "primary"),
        ("UNIQUE", "unique"),
        ("KEY", "index"),
        ("INDEX", "index"),
        ("FULLTEXT", "fulltext"),
        ("SPATIAL", "spatial"),
    ];
    KINDS.iter().find(|(word, _)| first.is(word)).map(|(_, kind)| *kind)
}

/// Whether an item that isn't read is a constraint, not a column: it is named (`CONSTRAINT x ...`) or begins with a
/// word SQL reserves for one. MySQL's `KEY` and `INDEX` items (and `FULLTEXT` and `SPATIAL`) begin with words a
/// PostgreSQL column may be named, unquoted.
fn reserved(item: &[Token], at: usize, named: bool) -> bool {
    let Some(first) = item.get(at) else { return named };
    let exclude = first.is("EXCLUDE") && item.get(at + 1).is_some_and(|t| t.is("USING") || t.punct("("));
    named || exclude || ["PRIMARY", "UNIQUE", "FOREIGN", "CHECK"].iter().any(|word| first.is(word))
}

/// Reads a `FOREIGN KEY (...) REFERENCES t (...) ON DELETE ...` clause from `at`, in a dump whose default schema is
/// `default`; `Err` with why it isn't read.
pub(super) fn foreign_key(
    item: &[Token],
    at: &mut usize,
    name: Option<String>,
    table: &str,
    origin: &Origin,
    default: Option<&str>,
) -> Result<ForeignKey, &'static str> {
    while item.get(*at).is_some_and(|t| t.is("FOREIGN") || t.is("KEY")) {
        *at += 1;
    }
    // MySQL's `FOREIGN KEY name (...)`.
    if item.get(*at).is_some_and(|t| !t.punct("(")) {
        *at += 1;
    }
    let columns = names(item, at).ok_or(UNREAD_CONSTRAINT)?;
    if !item.get(*at).is_some_and(|t| t.is("REFERENCES")) {
        return Err(UNREAD_CONSTRAINT);
    }
    *at += 1;
    let on = object(item, at).ok_or(UNREAD_CONSTRAINT)?;
    let on = on.local(default).ok_or(OTHER_SCHEMA_REFERENCE)?;
    let references = if item.get(*at).is_some_and(|t| t.punct("(")) {
        names(item, at).ok_or(UNREAD_CONSTRAINT)?
    } else {
        vec!["id".into()]
    };
    let mut key = ForeignKey {
        name: name.unwrap_or_else(|| index_name(table, &columns, "foreign")),
        columns,
        on: Some(on),
        references,
        on_delete: None,
        on_update: None,
        origin: origin.clone(),
    };
    actions(item, at, &mut key).ok_or(UNREAD_CONSTRAINT)?;
    Ok(key)
}

/// A foreign key's `ON DELETE` and `ON UPDATE` actions, from `at`.
fn actions(item: &[Token], at: &mut usize, key: &mut ForeignKey) -> Option<()> {
    while let Some(token) = item.get(*at) {
        *at += 1;
        if token.is("ON") {
            let event = item.get(*at)?.text.to_ascii_lowercase();
            *at += 1;
            let mut action = item.get(*at)?.text.to_ascii_lowercase();
            *at += 1;
            if matches!(action.as_str(), "set" | "no") {
                action = format!("{action} {}", item.get(*at)?.text.to_ascii_lowercase());
                *at += 1;
            }
            match event.as_str() {
                "delete" => key.on_delete = Some(action),
                "update" => key.on_update = Some(action),
                _ => {}
            }
        }
    }
    Some(())
}

/// A table constraint or MySQL index item of `CREATE TABLE`, or `ALTER TABLE ... ADD`'s, in a dump whose default
/// schema is `default`: added to `table`, a constraint not read, or a column.
pub(super) fn constraint(table: &mut Table, item: &[Token], origin: &Origin, default: Option<&str>) -> Item {
    let mut at = 0;
    let mut name = None;
    let named = item.first().is_some_and(|t| t.is("CONSTRAINT"));
    if named {
        name = item.get(1).and_then(Token::name).map(str::to_owned);
        at = 2;
    }
    let unread = match reserved(item, at, named) {
        true => Item::Unread(UNREAD_CONSTRAINT),
        false => Item::Column,
    };
    let Some(first) = item.get(at) else { return unread };
    if first.is("FOREIGN") {
        return match foreign_key(item, &mut at, name, &table.name, origin, default) {
            Ok(key) => {
                table.add_foreign_key(key);
                Item::Added
            }
            Err(reason) => Item::Unread(reason),
        };
    }
    let Some(kind) = index_kind(first) else { return unread };
    at += 1;
    while item.get(at).is_some_and(|t| t.is("KEY") || t.is("INDEX")) {
        at += 1;
    }
    if item.get(at).is_some_and(|t| !t.punct("(")) {
        name = item.get(at).and_then(Token::name).map(str::to_owned);
        at += 1;
    }
    let Some(columns) = names(item, &mut at) else { return unread };
    let name = name.unwrap_or_else(|| index_name(&table.name, &columns, kind));
    table.add_index(Index {
        kind,
        name,
        columns,
        options: Map::new(),
        origin: origin.clone(),
    });
    Item::Added
}
