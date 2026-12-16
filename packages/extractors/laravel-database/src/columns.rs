//! The columns each Blueprint column method adds, as Laravel 11's `Blueprint` defines them: their types, default
//! arguments and names, and the index `morphs` adds with its two columns.

use crate::state::{Column, Origin};
use projections_extractor_php_support::laravel::{model_foreign_key, model_table};
use serde_json::Map;

/// The default length of `string` and `char` columns (`Builder::$defaultStringLength`).
pub const STRING_LENGTH: u32 = 255;
/// The length of a ULID column (`Blueprint::ulid`).
const ULID_LENGTH: &str = "26";
/// The length of `rememberToken()`'s column.
const REMEMBER_TOKEN_LENGTH: &str = "100";
/// `decimal()`'s default total digits and places.
const DECIMAL_DEFAULT: [&str; 2] = ["8", "2"];

/// An argument as the method reads it.
#[derive(Clone, Debug)]
pub enum Value {
    Text(String),
    Texts(Vec<String>),
    Bool(bool),
    Absent,
}

impl Value {
    fn text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    fn flag(&self) -> bool {
        matches!(self, Value::Bool(true))
    }
}

/// What a column method adds: its columns, and the index `morphs` adds over them.
pub struct Added {
    pub columns: Vec<Column>,
    /// A foreign ID's default referenced table, for `constrained()`: the model's table for `foreignIdFor`.
    pub model_table: Option<String>,
    pub foreign_id: bool,
    /// `morphs`' index: its columns and its name, if given.
    pub index: Option<(Vec<String>, Option<String>)>,
}

/// The parameters of each column method Laravel defines, by lowercase name.
pub fn params(method: &str) -> Option<&'static [&'static str]> {
    Some(match method {
        "id" | "uuid" | "ipaddress" | "macaddress" | "foreignid" | "foreignuuid" | "boolean" | "json" | "jsonb" | "date" | "year"
        | "tinytext" | "text" | "mediumtext" | "longtext" | "increments" | "integerincrements" | "tinyincrements" | "smallincrements"
        | "mediumincrements" | "bigincrements" | "double" => &["column"],
        "char" | "string" => &["column", "length"],
        "integer" | "tinyinteger" | "smallinteger" | "mediuminteger" | "biginteger" => &["column", "autoIncrement", "unsigned"],
        "unsignedinteger" | "unsignedtinyinteger" | "unsignedsmallinteger" | "unsignedmediuminteger" | "unsignedbiginteger" => {
            &["column", "autoIncrement"]
        }
        "foreignidfor" => &["model", "column"],
        "foreignulid" | "ulid" => &["column", "length"],
        "float" => &["column", "precision"],
        "decimal" => &["column", "total", "places"],
        "enum" | "set" => &["column", "allowed"],
        "datetime" | "datetimetz" | "time" | "timetz" | "timestamp" | "timestamptz" => &["column", "precision"],
        "timestamps" | "nullabletimestamps" | "timestampstz" | "datetimes" => &["precision"],
        "softdeletes" | "softdeletestz" | "softdeletesdatetime" => &["column", "precision"],
        "binary" => &["column", "length", "fixed"],
        "geometry" | "geography" => &["column", "subtype", "srid"],
        "computed" => &["column", "expression"],
        "vector" => &["column", "dimensions"],
        "morphs"
        | "nullablemorphs"
        | "uuidmorphs"
        | "nullableuuidmorphs"
        | "ulidmorphs"
        | "nullableulidmorphs"
        | "numericmorphs"
        | "nullablenumericmorphs" => &["name", "indexName"],
        "remembertoken" => &[],
        _ => return None,
    })
}

fn column(name: &str, kind: &str, arguments: &[&str], origin: &Origin) -> Column {
    Column {
        name: name.to_owned(),
        kind: kind.to_owned(),
        arguments: arguments.iter().map(|a| (*a).to_owned()).collect(),
        unsigned: false,
        auto_increment: false,
        nullable: false,
        default: None,
        options: Map::new(),
        origin: origin.clone(),
    }
}

fn integer(name: &str, kind: &str, unsigned: bool, auto_increment: bool, origin: &Origin) -> Column {
    let mut column = column(name, kind, &[], origin);
    column.unsigned = unsigned;
    column.auto_increment = auto_increment;
    column
}

/// A precision argument, shown unless it is the database's default (`0` or absent).
fn precision(value: &Value) -> Vec<&str> {
    match value.text() {
        Some(precision) if precision != "0" => vec![precision],
        _ => vec![],
    }
}

/// The integer type an `*Increments` or `unsigned*` method names: `bigIncrements` is `bigInteger`.
fn integer_kind(method: &str) -> &'static str {
    match method.trim_start_matches("unsigned") {
        "tinyincrements" | "tinyinteger" => "tinyInteger",
        "smallincrements" | "smallinteger" => "smallInteger",
        "mediumincrements" | "mediuminteger" => "mediumInteger",
        "bigincrements" | "biginteger" => "bigInteger",
        _ => "integer",
    }
}

/// The columns `method` adds with `args` (bound to [`params`]), or why it can't tell: a required argument that isn't
/// a literal. `string_length` is `Schema::defaultStringLength()`'s, if a migration set it.
pub fn added(method: &str, args: &[Value], string_length: u32, origin: &Origin) -> Result<Added, String> {
    let absent = Value::Absent;
    let arg = |index: usize| args.get(index).unwrap_or(&absent);
    let name = |index: usize, default: Option<&str>| -> Result<String, String> {
        arg(index)
            .text()
            .or(default)
            .map(str::to_owned)
            .ok_or_else(|| "the column name is computed".to_owned())
    };
    let one = |column: Column| Added {
        columns: vec![column],
        model_table: None,
        foreign_id: false,
        index: None,
    };
    let length = string_length.to_string();
    Ok(match method {
        "id" => one(integer(&name(0, Some("id"))?, "bigInteger", true, true, origin)),
        "increments" | "integerincrements" | "tinyincrements" | "smallincrements" | "mediumincrements" | "bigincrements" => {
            one(integer(&name(0, None)?, integer_kind(method), true, true, origin))
        }
        "integer" | "tinyinteger" | "smallinteger" | "mediuminteger" | "biginteger" => {
            one(integer(&name(0, None)?, integer_kind(method), arg(2).flag(), arg(1).flag(), origin))
        }
        "unsignedinteger" | "unsignedtinyinteger" | "unsignedsmallinteger" | "unsignedmediuminteger" | "unsignedbiginteger" => {
            one(integer(&name(0, None)?, integer_kind(method), true, arg(1).flag(), origin))
        }
        "foreignid" => Added {
            foreign_id: true,
            ..one(integer(&name(0, None)?, "bigInteger", true, false, origin))
        },
        "foreignidfor" => {
            let model = arg(0).text().ok_or("the model is computed")?.to_owned();
            let column_name = arg(1).text().map_or_else(|| model_foreign_key(&model), str::to_owned);
            Added {
                foreign_id: true,
                model_table: Some(model_table(&model)),
                ..one(integer(&column_name, "bigInteger", true, false, origin))
            }
        }
        "foreignuuid" => Added {
            foreign_id: true,
            ..one(column(&name(0, None)?, "uuid", &[], origin))
        },
        "foreignulid" => Added {
            foreign_id: true,
            ..one(column(&name(0, None)?, "char", &[arg(1).text().unwrap_or(ULID_LENGTH)], origin))
        },
        "char" | "string" => one(column(&name(0, None)?, method, &[arg(1).text().unwrap_or(&length)], origin)),
        "tinytext" | "text" | "mediumtext" | "longtext" => {
            let kind = match method {
                "tinytext" => "tinyText",
                "mediumtext" => "mediumText",
                "longtext" => "longText",
                _ => "text",
            };
            one(column(&name(0, None)?, kind, &[], origin))
        }
        "float" => one(column(
            &name(0, None)?,
            "float",
            &arg(1).text().into_iter().collect::<Vec<_>>(),
            origin,
        )),
        "double" => one(column(&name(0, None)?, "double", &[], origin)),
        "decimal" => one(column(
            &name(0, None)?,
            "decimal",
            &[
                arg(1).text().unwrap_or(DECIMAL_DEFAULT[0]),
                arg(2).text().unwrap_or(DECIMAL_DEFAULT[1]),
            ],
            origin,
        )),
        "enum" | "set" => {
            let Value::Texts(allowed) = arg(1) else {
                return Err("the allowed values are computed".into());
            };
            let quoted: Vec<String> = allowed.iter().map(|v| format!("'{}'", v.replace('\'', "''"))).collect();
            let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
            one(column(&name(0, None)?, method, &quoted, origin))
        }
        "boolean" | "json" | "jsonb" | "date" | "year" | "uuid" => {
            let default = if method == "uuid" { Some("uuid") } else { None };
            one(column(&name(0, default)?, method, &[], origin))
        }
        "ulid" => one(column(
            &name(0, Some("ulid"))?,
            "char",
            &[arg(1).text().unwrap_or(ULID_LENGTH)],
            origin,
        )),
        "ipaddress" => one(column(&name(0, Some("ip_address"))?, "ipAddress", &[], origin)),
        "macaddress" => one(column(&name(0, Some("mac_address"))?, "macAddress", &[], origin)),
        "datetime" | "datetimetz" | "time" | "timetz" | "timestamp" | "timestamptz" => {
            let kind = match method {
                "datetime" => "dateTime",
                "datetimetz" => "dateTimeTz",
                "timetz" => "timeTz",
                "timestamptz" => "timestampTz",
                other => other,
            };
            one(column(&name(0, None)?, kind, &precision(arg(1)), origin))
        }
        "timestamps" | "nullabletimestamps" | "timestampstz" | "datetimes" => {
            let kind = match method {
                "timestampstz" => "timestampTz",
                "datetimes" => "dateTime",
                _ => "timestamp",
            };
            let columns = ["created_at", "updated_at"]
                .iter()
                .map(|name| {
                    let mut column = column(name, kind, &precision(arg(0)), origin);
                    column.nullable = true;
                    column
                })
                .collect();
            Added {
                columns,
                model_table: None,
                foreign_id: false,
                index: None,
            }
        }
        "softdeletes" | "softdeletestz" | "softdeletesdatetime" => {
            let kind = match method {
                "softdeletestz" => "timestampTz",
                "softdeletesdatetime" => "dateTime",
                _ => "timestamp",
            };
            let mut column = column(&name(0, Some("deleted_at"))?, kind, &precision(arg(1)), origin);
            column.nullable = true;
            one(column)
        }
        "binary" => {
            let mut arguments: Vec<&str> = arg(1).text().into_iter().collect();
            if arg(2).flag() {
                arguments.push("fixed");
            }
            one(column(&name(0, None)?, "binary", &arguments, origin))
        }
        "geometry" | "geography" => {
            let arguments: Vec<&str> = [arg(1).text(), arg(2).text()].into_iter().flatten().collect();
            one(column(&name(0, None)?, method, &arguments, origin))
        }
        "computed" => {
            let mut column = column(&name(0, None)?, "computed", &[], origin);
            if let Some(expression) = arg(1).text() {
                column.options.insert("expression".into(), expression.into());
            }
            one(column)
        }
        "vector" => one(column(
            &name(0, None)?,
            "vector",
            &arg(1).text().into_iter().collect::<Vec<_>>(),
            origin,
        )),
        "morphs"
        | "nullablemorphs"
        | "uuidmorphs"
        | "nullableuuidmorphs"
        | "ulidmorphs"
        | "nullableulidmorphs"
        | "numericmorphs"
        | "nullablenumericmorphs" => {
            let base = name(0, None).map_err(|_| "the relation name is computed".to_owned())?;
            let nullable = method.starts_with("nullable");
            let mut type_column = column(&format!("{base}_type"), "string", &[&length], origin);
            let mut id_column = match method.trim_start_matches("nullable") {
                "uuidmorphs" => column(&format!("{base}_id"), "uuid", &[], origin),
                "ulidmorphs" => column(&format!("{base}_id"), "char", &[ULID_LENGTH], origin),
                _ => integer(&format!("{base}_id"), "bigInteger", true, false, origin),
            };
            type_column.nullable = nullable;
            id_column.nullable = nullable;
            let index = vec![type_column.name.clone(), id_column.name.clone()];
            Added {
                columns: vec![type_column, id_column],
                model_table: None,
                foreign_id: false,
                index: Some((index, arg(1).text().map(str::to_owned))),
            }
        }
        "remembertoken" => {
            let mut column = column("remember_token", "string", &[REMEMBER_TOKEN_LENGTH], origin);
            column.nullable = true;
            one(column)
        }
        _ => return Err(format!("{method} isn't a Blueprint column method")),
    })
}

/// The type a column shows: its Blueprint type, `unsigned` integers as their `unsigned*` method names them, with its
/// arguments: `string(255)`, `unsignedBigInteger`, `decimal(8, 2)`, `enum('draft', 'published')`.
pub fn shown_type(column: &Column) -> String {
    let integer = column.kind.to_ascii_lowercase().ends_with("integer");
    let base = if column.unsigned && integer {
        let mut chars = column.kind.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase()).into_iter();
        format!("unsigned{}", first.chain(chars).collect::<String>())
    } else {
        column.kind.clone()
    };
    if column.arguments.is_empty() {
        base
    } else {
        format!("{base}({})", column.arguments.join(", "))
    }
}
