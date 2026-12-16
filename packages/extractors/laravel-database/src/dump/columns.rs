//! Column definitions: a column's name, type, nullability, default and constraints.

use super::*;

/// Words that end a column's type and start its constraints.
pub(super) const COLUMN_KEYWORDS: [&str; 17] = [
    "NOT",
    "NULL",
    "DEFAULT",
    "PRIMARY",
    "UNIQUE",
    "AUTO_INCREMENT",
    "AUTOINCREMENT",
    "COMMENT",
    "CHARACTER",
    "CHARSET",
    "COLLATE",
    "GENERATED",
    "REFERENCES",
    "CHECK",
    "CONSTRAINT",
    "ON",
    "AS",
];

pub(super) fn column(item: &[Token], origin: &Origin) -> Option<(Column, bool, bool)> {
    let name = item.first()?.name()?.to_owned();
    let mut at = 1;
    let (mut words, mut arguments, mut unsigned) = (Vec::new(), Vec::new(), false);
    while let Some(token) = item.get(at) {
        // PostgreSQL's `character varying` is a type; `CHARACTER SET` a column's character set.
        let character_type = token.is("CHARACTER") && !item.get(at + 1).is_some_and(|t| t.is("SET"));
        if token.kind == Kind::Word && COLUMN_KEYWORDS.iter().any(|k| token.is(k)) && !character_type {
            break;
        }
        if token.punct("(") {
            arguments = group(item, &mut at)?
                .iter()
                .map(|arg| {
                    let quoted = arg.len() == 1 && arg[0].kind == Kind::String;
                    let text: Vec<&str> = arg.iter().map(|t| t.text.as_str()).collect();
                    if quoted {
                        format!("'{}'", arg[0].text.replace('\'', "''"))
                    } else {
                        text.join(" ")
                    }
                })
                .collect();
            continue;
        }
        if token.is("unsigned") {
            unsigned = true;
        } else if token.is("zerofill") || token.punct("[") || token.punct("]") {
        } else {
            words.push(token.text.clone());
        }
        at += 1;
    }
    let (kind, arguments, serial) = blueprint_type(&words, &arguments, unsigned);
    let mut column = Column {
        name,
        kind,
        arguments,
        unsigned,
        auto_increment: serial,
        nullable: true,
        default: None,
        options: Map::new(),
        origin: origin.clone(),
    };
    let (mut primary, mut unique) = (false, false);
    while let Some(token) = item.get(at) {
        at += 1;
        if token.is("NOT") && item.get(at).is_some_and(|t| t.is("NULL")) {
            column.nullable = false;
            at += 1;
        } else if token.is("NULL") {
            column.nullable = true;
        } else if token.is("DEFAULT") {
            let start = at;
            let mut depth = 0;
            while let Some(t) = item.get(at) {
                if depth == 0 && t.kind == Kind::Word && COLUMN_KEYWORDS.iter().any(|k| t.is(k)) && at > start {
                    break;
                }
                if t.punct("(") {
                    depth += 1;
                } else if t.punct(")") {
                    depth -= 1;
                }
                at += 1;
            }
            let (value, expression) = default(&item[start..at], &column.kind);
            if expression && value.as_str().is_some_and(|v| v.starts_with("nextval")) {
                column.auto_increment = true;
                continue;
            }
            // `DEFAULT NULL` is what a nullable column without a default dumps as.
            if value.is_null() {
                continue;
            }
            column.default = Some(value);
            if expression {
                column.options.insert("defaultExpression".into(), json!(true));
            }
        } else if token.is("PRIMARY") {
            primary = true;
            at += 1;
        } else if token.is("UNIQUE") {
            unique = true;
        } else if token.is("AUTO_INCREMENT") || token.is("AUTOINCREMENT") {
            column.auto_increment = true;
        } else if token.is("COMMENT") {
            if let Some(comment) = item.get(at) {
                column.options.insert("comment".into(), json!(comment.text));
                at += 1;
            }
        } else if token.is("ON") && item.get(at).is_some_and(|t| t.is("UPDATE")) {
            if let Some(value) = item.get(at + 1) {
                column.options.insert("onUpdate".into(), json!(value.text));
                at += 2;
            }
        } else if token.is("CHARACTER") || token.is("CHARSET") || token.is("COLLATE") {
            // The table's or database's character set; Laravel only writes one the migration names.
            at += if token.is("CHARACTER") { 2 } else { 1 };
        }
    }
    Some((column, primary, unique))
}
