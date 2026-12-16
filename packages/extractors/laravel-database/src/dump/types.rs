//! SQL types as the Blueprint types that create them, and defaults as values or expressions.

use super::*;

/// MySQL's `tinyint(1)`, which Laravel's `boolean` creates.
pub(super) const BOOLEAN_TINYINT: &str = "1";
/// A SQL type's Blueprint type and arguments.
pub(super) fn blueprint_type(words: &[String], arguments: &[String], unsigned: bool) -> (String, Vec<String>, bool) {
    let joined = words.join(" ").to_ascii_lowercase();
    let first = words.first().map(|w| w.to_ascii_lowercase()).unwrap_or_default();
    let args = arguments.to_vec();
    let tz = joined.contains("with time zone");
    let precision = |args: Vec<String>| args.into_iter().filter(|a| a != "0").collect::<Vec<_>>();
    let (kind, args) = match first.as_str() {
        "bigint" | "int8" | "bigserial" => ("bigInteger", vec![]),
        "int" | "integer" | "int4" | "serial" => ("integer", vec![]),
        "mediumint" => ("mediumInteger", vec![]),
        "smallint" | "int2" | "smallserial" => ("smallInteger", vec![]),
        "tinyint" if args == [BOOLEAN_TINYINT] && !unsigned => ("boolean", vec![]),
        "tinyint" => ("tinyInteger", vec![]),
        "boolean" | "bool" => ("boolean", vec![]),
        // SQLite's `varchar` has no length; Laravel's `string` has its default one.
        "varchar" | "nvarchar" if args.is_empty() => ("string", vec![crate::columns::STRING_LENGTH.to_string()]),
        "varchar" | "nvarchar" => ("string", args),
        "character" if joined.starts_with("character varying") => ("string", args),
        "char" | "character" | "bpchar" => ("char", args),
        "text" | "tinytext" | "mediumtext" | "longtext" => (
            match first.as_str() {
                "tinytext" => "tinyText",
                "mediumtext" => "mediumText",
                "longtext" => "longText",
                _ => "text",
            },
            vec![],
        ),
        "timestamp" | "timestamptz" => (
            if tz || first == "timestamptz" { "timestampTz" } else { "timestamp" },
            precision(args),
        ),
        "datetime" => ("dateTime", precision(args)),
        "time" | "timetz" => (if tz || first == "timetz" { "timeTz" } else { "time" }, precision(args)),
        "date" => ("date", vec![]),
        "year" => ("year", vec![]),
        "decimal" | "numeric" => ("decimal", args),
        "double" | "float8" => ("double", vec![]),
        "float" | "real" | "float4" => ("float", args),
        "json" => ("json", vec![]),
        "jsonb" => ("jsonb", vec![]),
        "uuid" => ("uuid", vec![]),
        "inet" => ("ipAddress", vec![]),
        "macaddr" => ("macAddress", vec![]),
        "enum" | "set" => (first.as_str(), args),
        "binary" | "varbinary" | "blob" | "bytea" | "longblob" | "mediumblob" | "tinyblob" => ("binary", vec![]),
        "geometry" | "geography" | "point" | "polygon" | "linestring" => ("geometry", vec![]),
        _ => return (joined, args, false),
    };
    let integer = kind.ends_with("Integer") || kind == "integer";
    let serial = first.ends_with("serial");
    (kind.to_owned(), args, integer && serial)
}

/// A default's value: a number or boolean the column's type reads it as, a string, `null`, or an expression.
pub(super) fn default(tokens: &[Token], kind: &str) -> (Value, bool) {
    let Some(first) = tokens.first() else {
        return (Value::Null, false);
    };
    let numeric = kind.to_ascii_lowercase().contains("int") || matches!(kind, "decimal" | "double" | "float");
    match (&first.kind, tokens.len()) {
        (Kind::Word, 1) if first.is("NULL") => (Value::Null, false),
        (Kind::Word, 1) if first.is("true") || first.is("false") => (json!(first.is("true")), false),
        (Kind::String | Kind::Number, _) if kind == "boolean" && matches!(first.text.as_str(), "0" | "1") => {
            (json!(first.text == "1"), false)
        }
        (Kind::String | Kind::Number, _) if numeric => match first.text.parse::<i64>() {
            Ok(number) => (json!(number), false),
            Err(_) => (first.text.parse::<f64>().map_or_else(|_| json!(first.text), Value::from), false),
        },
        // pg_dump casts a string default: `'draft'::character varying`.
        (Kind::String, _) if tokens.len() == 1 || tokens[1].punct("::") => (json!(first.text), false),
        (Kind::Number, 1) => (json!(first.text), false),
        _ => {
            let text: Vec<&str> = tokens.iter().map(|t| t.text.as_str()).collect();
            (
                json!(text.join(" ").replace(" ( ", "(").replace(" )", ")").replace("( ", "(")),
                true,
            )
        }
    }
}
