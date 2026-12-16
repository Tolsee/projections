//! Listed resources: one entity per what-if change that leaves a resource in scope.

use super::{Resource, Resources};
use crate::payload::{Secrets, remove_path};
use crate::resource_id::{ResourceId, parse_id};
use anyhow::{Context as _, Result, bail, ensure};
use projections_extractor_sdk::{array, text};
use serde_json::{Map, Value, json};

/// The entity kind of a resource.
pub const KIND_RESOURCE: &str = "resource";
/// The entity kind of a resource group.
pub const KIND_RESOURCE_GROUP: &str = "resource-group";

/// The infrastructure model's action for a what-if `changeType`: `None` for a resource it leaves as it is. A change type
/// what-if doesn't document fails.
pub fn action(change_type: &str) -> Result<Option<&'static str>> {
    Ok(match change_type {
        "Create" => Some("create"),
        "Modify" => Some("update"),
        "Deploy" => Some("deploy"),
        "Delete" => Some("delete"),
        "NoChange" | "Ignore" | "Unsupported" => None,
        other => bail!("Unsupported what-if changeType {other}"),
    })
}

/// The resources the changes in a what-if `result` leave, by key, and the raw IDs of the resources they delete. Their
/// values are the payloads' without the `back_references` properties and with `secrets` replaced.
pub fn listed(result: &Value, secrets: &Secrets, back_references: &[String]) -> Result<(Resources, Vec<String>)> {
    let mut resources = Resources::new();
    let mut destroyed = vec![];
    for change in array(&result["changes"], "what-if changes")? {
        let raw_id = text(&change["resourceId"], "change.resourceId")?;
        let id = parse_id(raw_id).with_context(|| format!("Unrecognized resource ID {raw_id}"))?;
        let change_type = text(&change["changeType"], "change.changeType")?;
        let action = action(change_type)?;
        if action == Some("delete") {
            destroyed.push(raw_id.to_owned());
            continue;
        }
        let payload = match &change["after"] {
            Value::Null => change["before"].clone(),
            after => after.clone(),
        };
        let entity = resource_entity(&id, raw_id, action, change, &payload, secrets, back_references);
        ensure!(!resources.contains_key(&id.key), "What-if lists {raw_id} twice");
        resources.insert(id.key.clone(), Resource { id, entity, payload });
    }
    Ok((resources, destroyed))
}

/// The entity of the resource `id` (spelled `raw_id` by ARM) that a what-if `change` with `action` leaves with
/// `payload`.
pub fn resource_entity(
    id: &ResourceId,
    raw_id: &str,
    action: Option<&str>,
    change: &Value,
    payload: &Value,
    secrets: &Secrets,
    back_references: &[String],
) -> Value {
    let kind = if id.resource_type == "Microsoft.Resources/resourceGroups" {
        KIND_RESOURCE_GROUP
    } else {
        KIND_RESOURCE
    };
    let data = data(id, raw_id, action, change, payload, secrets, back_references);
    json!({"id":id.key,"kind":kind,"label":id.names.last().unwrap(),"data":data,"confidence":"authoritative"})
}

fn data(
    id: &ResourceId,
    raw_id: &str,
    action: Option<&str>,
    change: &Value,
    payload: &Value,
    secrets: &Secrets,
    back_references: &[String],
) -> Map<String, Value> {
    let change_type = change["changeType"].as_str().unwrap_or_default();
    let mut data = Map::new();
    data.insert("type".into(), json!(id.resource_type));
    data.insert("provider".into(), json!(id.resource_type.split('/').next().unwrap_or_default()));
    data.insert("address".into(), json!(raw_id));
    if let Some(action) = action {
        data.insert("action".into(), json!(action));
    }
    change_details(change_type, change, &mut data);
    if let Some(values) = values(payload, secrets, back_references) {
        data.insert("values".into(), values);
    }
    data
}

/// What the change type says beyond its action: unmanaged, unsupported or which properties change.
fn change_details(change_type: &str, change: &Value, data: &mut Map<String, Value>) {
    match change_type {
        "Ignore" => {
            data.insert("managed".into(), json!(false));
        }
        "Unsupported" => {
            data.insert(
                "unsupportedReason".into(),
                json!(change["unsupportedReason"].as_str().unwrap_or("unknown")),
            );
        }
        "Modify" => {
            let mut paths: Vec<String> = change["delta"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| d["propertyChangeType"] != "NoEffect")
                .filter_map(|d| d["path"].as_str().map(str::to_owned))
                .collect();
            paths.sort();
            paths.dedup();
            if !paths.is_empty() {
                data.insert("changedProperties".into(), json!(paths));
            }
        }
        _ => {}
    }
}

/// The payload's safe values, without back-references (the property paths [`crate::references`] skips, too); `None`
/// when there are none.
fn values(payload: &Value, secrets: &Secrets, back_references: &[String]) -> Option<Value> {
    if !payload.is_object() {
        return None;
    }
    let mut raw = Value::Object(Map::new());
    for key in ["location", "kind", "sku", "zones", "tags", "properties"] {
        if let Some(value) = payload.get(key).filter(|v| !v.is_null()) {
            raw[key] = value.clone();
        }
    }
    for path in back_references {
        remove_path(&mut raw, path);
    }
    let values: Map<String, Value> = raw
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), secrets.safe(value)))
        .collect();
    (!values.is_empty()).then_some(Value::Object(values))
}
