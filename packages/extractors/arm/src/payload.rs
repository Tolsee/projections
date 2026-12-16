//! Resource payloads: which properties are back-references or secrets, and the resource IDs they hold.

use crate::resource_id::{ResourceId, parse_id};
use serde_json::{Value, json};

/// Read-only properties ARM fills in on the *referenced* resource, pointing back
/// at whatever uses it (a subnet's `ipConfigurations`, a disk's `managedBy`).
/// They restate a reference in the opposite direction, so they are neither
/// references nor values.
pub const BACK_REFERENCES: &[&str] = &[
    "backendIPConfigurations",
    "ipConfiguration",
    "ipConfigurations",
    "loadBalancerBackendAddresses",
    "managedBy",
    "networkInterfaces",
    "privateEndpoint",
    "privateEndpointConnections",
    "privateEndpoints",
    "resourceNavigationLinks",
    "serviceAssociationLinks",
    "subnets",
    "virtualMachine",
];

/// Words that, anywhere in a property's name (case-insensitively), say it holds a secret.
pub const SECRET_WORDS: &[&str] = &["password", "secret", "token", "connectionstring", "sas", "credential", "key"];

/// Endings of property names that name or identify a secret rather than hold it (`keyVaultId`, `keyName`).
pub const IDENTIFIER_SUFFIXES: &[&str] = &[
    "id",
    "ids",
    "uri",
    "url",
    "name",
    "names",
    "source",
    "type",
    "version",
    "size",
    "length",
    "expiry",
    "vault",
    "policy",
    "policies",
    "permissions",
];

/// Read-only bookkeeping ARM adds to a payload, left out of its values.
pub const BOOKKEEPING: &[&str] = &["etag", "provisioningState", "resourceGuid"];

/// What a secret's value is replaced with.
pub const SENSITIVE: &str = "(sensitive value)";

/// What a template expression ARM can't evaluate before deployment is replaced with.
pub const KNOWN_AFTER_DEPLOYMENT: &str = "(known after deployment)";

/// Which properties hold secrets, by name: ARM marks no value sensitive, so a payload's values are kept only when their
/// property's name doesn't say it holds one. The default is the built-in's rule; a team adds its own words (or
/// identifier endings) for the names it gives secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secrets {
    /// Lower-case words that, anywhere in a property's name, say it holds a secret.
    pub words: Vec<String>,
    /// Lower-case endings of names that say a property identifies a secret rather than holds it.
    pub identifiers: Vec<String>,
}

impl Default for Secrets {
    fn default() -> Self {
        let owned = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        Secrets {
            words: owned(SECRET_WORDS),
            identifiers: owned(IDENTIFIER_SUFFIXES),
        }
    }
}

impl Secrets {
    /// Whether a property named `key` holds a secret.
    pub fn sensitive(&self, key: &str) -> bool {
        let key = key.to_lowercase();
        self.words.iter().any(|word| key.contains(word.as_str())) && !self.identifiers.iter().any(|suffix| key.ends_with(suffix.as_str()))
    }

    /// Payload values with secret-named properties replaced and unevaluated template
    /// expressions marked; read-only bookkeeping (etag, provisioning state) is dropped.
    pub fn safe(&self, value: &Value) -> Value {
        match value {
            Value::Object(m) => Value::Object(
                m.iter()
                    .filter(|(k, v)| !v.is_null() && !BOOKKEEPING.contains(&k.as_str()))
                    .map(|(k, v)| {
                        let v = if self.sensitive(k) && !v.is_boolean() {
                            json!(SENSITIVE)
                        } else {
                            self.safe(v)
                        };
                        (k.clone(), v)
                    })
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(|v| self.safe(v)).collect()),
            Value::String(s) if template_expression(s) => json!(KNOWN_AFTER_DEPLOYMENT),
            _ => value.clone(),
        }
    }
}

/// Whether `text` is a template expression (`[parameters('name')]`) rather than a literal (`[[literal]`).
pub fn template_expression(text: &str) -> bool {
    text.starts_with('[') && !text.starts_with("[[") && text.ends_with(']')
}

/// Removes the property at `path` from `value`, a payload or part of one: a readable property path as
/// [`resource_ids`] writes it, so it matches the same properties. Its segments are object keys, any of which may be
/// inside a `properties` object, as ARM nests a sub-resource's own; arrays are looked into element by element.
pub fn remove_path(value: &mut Value, path: &str) {
    let segments: Vec<&str> = path.split('.').collect();
    remove_segments(value, &segments);
}

fn remove_segments(value: &mut Value, segments: &[&str]) {
    let Some((first, rest)) = segments.split_first() else {
        return;
    };
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| remove_segments(item, segments)),
        Value::Object(map) => {
            match rest.is_empty() {
                true => {
                    map.remove(*first);
                }
                false => {
                    if let Some(child) = map.get_mut(*first) {
                        remove_segments(child, rest);
                    }
                }
            }
            if let Some(inner) = map.get_mut("properties") {
                remove_segments(inner, segments);
            }
        }
        _ => {}
    }
}

/// Every string anywhere in a payload but its own `id` that parses as a resource ID, with a readable property path:
/// without `properties` and a trailing `id` (`ipConfigurations.subnet`).
pub fn resource_ids(payload: &Value) -> Vec<(String, ResourceId)> {
    let mut found = vec![];
    if let Some(payload) = payload.as_object() {
        for (key, value) in payload {
            if key != "id" {
                let mut path = vec![key.clone()];
                collect_ids(value, &mut path, &mut found);
            }
        }
    }
    found
}

fn collect_ids(value: &Value, path: &mut Vec<String>, found: &mut Vec<(String, ResourceId)>) {
    match value {
        Value::Object(m) => {
            for (k, v) in m {
                path.push(k.clone());
                collect_ids(v, path, found);
                path.pop();
            }
        }
        Value::Array(a) => a.iter().for_each(|v| collect_ids(v, path, found)),
        Value::String(s) => {
            if let Some(id) = parse_id(s) {
                let mut readable: Vec<&str> = path.iter().map(String::as_str).filter(|p| *p != "properties").collect();
                if readable.last() == Some(&"id") && readable.len() > 1 {
                    readable.pop();
                }
                found.push((readable.join("."), id));
            }
        }
        _ => {}
    }
}
