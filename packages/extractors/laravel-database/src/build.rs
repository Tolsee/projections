//! The `database/v0` extraction of the tables migrations build: one entity per table, column, index and foreign key,
//! linked as the database renderer draws them.

use crate::columns::shown_type;
use crate::state::{Column, ForeignKey, Index, Origin, State, Table};
use projections_extractor_sdk::percent;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// What a table's ID is made of: its application's directory (`""` at the repository root), its connection (`""` for
/// the default one) and its name. `table:users`, `table:api/users`, `table:@analytics/events`.
pub fn table_id(app: &str, connection: &str, name: &str) -> String {
    let mut parts = Vec::new();
    if !app.is_empty() {
        parts.push(percent(app.trim_end_matches('/')));
    }
    if !connection.is_empty() {
        parts.push(format!("@{}", percent(connection)));
    }
    parts.push(percent(name));
    format!("table:{}", parts.join("/"))
}

fn child(kind: &str, parent: &str, parts: &[&str]) -> String {
    let parts: Vec<String> = parts.iter().map(|p| percent(p)).collect();
    format!("{kind}:{}/{}", parent.split_once(':').map_or(parent, |(_, id)| id), parts.join("/"))
}

struct Builder {
    entities: Vec<Value>,
    relationships: Vec<Value>,
    ids: BTreeSet<String>,
}

fn evidence(origin: &Origin) -> Value {
    json!([{"kind":"laravel-schema","source":origin.source,"location":{"line":origin.line}}])
}

impl Builder {
    /// Adds an entity; one whose ID is taken (two indexes of one name) is numbered.
    fn entity(&mut self, kind: &str, identity: String, label: &str, data: Map<String, Value>, origin: &Origin) -> String {
        let mut unique = identity.clone();
        let mut count = 1;
        while !self.ids.insert(unique.clone()) {
            count += 1;
            unique = format!("{identity} #{count}");
        }
        self.entities.push(json!({
            "id": unique, "kind": kind, "label": label, "data": data, "confidence": "authoritative",
            "evidence": evidence(origin),
        }));
        unique
    }

    fn relationship(&mut self, kind: &str, from: &str, to: &str, origin: &Origin) {
        let identity = format!("{kind}:{from}->{to}");
        if self.ids.insert(identity.clone()) {
            self.relationships.push(json!({
                "id": identity, "kind": kind, "from": from, "to": to, "confidence": "authoritative",
                "evidence": evidence(origin),
            }));
        }
    }
}

fn column(builder: &mut Builder, table_id: &str, primary: &[String], column: &Column) {
    let mut data = Map::new();
    data.insert("table".into(), json!(table_id));
    data.insert("type".into(), json!(shown_type(column)));
    data.insert("blueprintType".into(), json!(column.kind));
    data.insert("nullable".into(), json!(column.nullable));
    data.insert(
        "primaryKey".into(),
        json!(primary.iter().any(|p| p.eq_ignore_ascii_case(&column.name))),
    );
    data.insert("autoIncrement".into(), json!(column.auto_increment));
    data.insert("unsigned".into(), json!(column.unsigned));
    data.insert("hasDefault".into(), json!(column.default.is_some()));
    data.insert("default".into(), column.default.clone().unwrap_or(Value::Null));
    for (key, value) in &column.options {
        data.insert(key.clone(), value.clone());
    }
    let identity = child("column", table_id, &[&column.name]);
    let id = builder.entity("column", identity, &column.name, data, &column.origin);
    builder.relationship("contains", table_id, &id, &column.origin);
}

/// An index's constraint type, as the database renderer names it.
fn index_type(index: &Index) -> &'static str {
    match index.kind {
        "primary" => "primary-key",
        other => other,
    }
}

fn index(builder: &mut Builder, table: &Table, table_id: &str, index: &Index) {
    let kind = index_type(index);
    // A table has one primary key, whatever the database names it.
    let discriminator = if kind == "primary-key" { "primary" } else { index.name.as_str() };
    let identity = child("constraint", table_id, &[kind, discriminator]);
    let mut data = Map::new();
    data.insert("table".into(), json!(table_id));
    data.insert("type".into(), json!(kind));
    data.insert("columns".into(), json!(index.columns));
    data.insert("databaseName".into(), json!(index.name));
    for (key, value) in &index.options {
        data.insert(key.clone(), value.clone());
    }
    let id = builder.entity("constraint", identity, &index.name, data, &index.origin);
    builder.relationship("contains", table_id, &id, &index.origin);
    for name in &index.columns {
        if let Some(column) = table.column(name) {
            builder.relationship("constrains", &id, &child("column", table_id, &[&column.name]), &index.origin);
        }
    }
}

fn foreign_key(builder: &mut Builder, state: &State, app: &str, table: &Table, from_id: &str, key: &ForeignKey) {
    let target = key.on.as_deref().and_then(|on| state.table(&table.connection, on));
    let target_id = key
        .on
        .as_deref()
        .map(|on| table_id(app, &table.connection, target.map_or(on, |t| &t.name)));
    let identity = child("constraint", from_id, &["foreign-key", &key.name]);
    let mut data = Map::new();
    data.insert("table".into(), json!(from_id));
    data.insert("type".into(), json!("foreign-key"));
    data.insert("columns".into(), json!(key.columns));
    data.insert("databaseName".into(), json!(key.name));
    data.insert("target".into(), json!(target_id));
    data.insert("references".into(), json!(key.references));
    data.insert("onDelete".into(), json!(key.on_delete));
    data.insert("onUpdate".into(), json!(key.on_update));
    let id = builder.entity("constraint", identity, &key.name, data, &key.origin);
    builder.relationship("contains", from_id, &id, &key.origin);
    let (Some(target), Some(target_id)) = (target, target_id) else {
        return;
    };
    builder.relationship("references", &id, &target_id, &key.origin);
    for (column, reference) in key.columns.iter().zip(&key.references) {
        let Some(column) = table.column(column) else { continue };
        let column_id = child("column", from_id, &[&column.name]);
        builder.relationship("constrains", &id, &column_id, &key.origin);
        if let Some(reference) = target.column(reference) {
            let reference_id = child("column", &target_id, &[&reference.name]);
            builder.relationship("foreign-key", &column_id, &reference_id, &key.origin);
        }
    }
}

/// The entities and relationships of each application's state, by its directory.
pub fn extraction(applications: &[(String, &State)]) -> (Vec<Value>, Vec<Value>) {
    let mut builder = Builder {
        entities: Vec::new(),
        relationships: Vec::new(),
        ids: BTreeSet::new(),
    };
    for (app, state) in applications {
        for table in &state.tables {
            let identity = table_id(app, &table.connection, &table.name);
            let mut data = table.options.clone();
            data.insert(
                "database".into(),
                if table.connection.is_empty() {
                    Value::Null
                } else {
                    json!(table.connection)
                },
            );
            if !app.is_empty() {
                data.insert("application".into(), json!(app.trim_end_matches('/')));
            }
            if table.external {
                data.insert("external".into(), json!(true));
            }
            let table_id = builder.entity("table", identity, &table.name, data, &table.origin);
            let primary = table.primary_key();
            for item in &table.columns {
                column(&mut builder, &table_id, &primary, item);
            }
            for item in &table.indexes {
                // A one-column key shows on its column; a composite one is a row of its own.
                if item.kind == "primary" && item.columns.len() < 2 {
                    continue;
                }
                index(&mut builder, table, &table_id, item);
            }
            for key in &table.foreign_keys {
                foreign_key(&mut builder, state, app, table, &table_id, key);
            }
        }
    }
    (builder.entities, builder.relationships)
}
