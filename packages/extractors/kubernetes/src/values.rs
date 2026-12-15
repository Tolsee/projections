//! An object's fields as values, one per path, with the secrets Projections never copies replaced.

use crate::object::Object;
use projections_extractor_sdk::sha256;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// What a value Projections never copies reads.
pub const SENSITIVE: &str = "(sensitive value)";

/// The longest text written out; a longer one reads as its size and digest.
const LONGEST_TEXT: usize = 240;

/// How many characters of a text's digest tell two versions of it apart.
const DIGEST_LENGTH: usize = 12;

/// The metadata that identifies the object, which its resource says already, or that a cluster writes. The last
/// applied configuration repeats the whole object, a Secret's values included.
const UNREAD_METADATA: [&str; 9] = [
    "name",
    "generateName",
    "namespace",
    "creationTimestamp",
    "generation",
    "managedFields",
    "resourceVersion",
    "selfLink",
    "uid",
];
const LAST_APPLIED: &str = "kubectl.kubernetes.io/last-applied-configuration";

/// The fields that name an item of a list, in the order they are tried.
const ITEM_NAMES: [&str; 8] = ["name", "key", "mountPath", "containerPort", "port", "host", "path", "ip"];

/// The user and password of a URL.
static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([A-Za-z][A-Za-z0-9+.-]*://[^\s:/@]*):([^\s/@]+)@").expect("valid pattern"));
/// A named setting in a text: `--token=…`, `PASSWORD=…`, `Password=…;`.
static SETTING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([A-Za-z0-9_.-]+)=([^\s;&"']+)"#).expect("valid pattern"));

/// The fields of an object as values, keyed by their path: `spec.replicas`,
/// `spec.template.spec.containers[api].image`. An item of a list is keyed by what names it (its name, key, path or
/// port) where that tells every item apart, else by its position, so adding a container leaves the others' keys alone.
/// A list of plain values is one value. Its identity, its status and what a cluster writes are left out, as are a
/// Secret's values and literals under secret-sounding names ([`SENSITIVE`]).
pub fn values(object: &Object) -> Map<String, Value> {
    let mut out = Map::new();
    let secret = object.kind() == "Secret" && object.group().is_empty();
    for (key, value) in object.value.as_object().into_iter().flatten() {
        match key.as_str() {
            "apiVersion" | "kind" | "status" => {}
            "metadata" => metadata(value, &mut out),
            "data" | "stringData" if secret => {
                for name in value.as_object().into_iter().flatten().map(|(name, _)| name) {
                    out.insert(join(key, name), json!(SENSITIVE));
                }
            }
            _ => field(key, key, value, &mut out),
        }
    }
    out
}

fn metadata(value: &Value, out: &mut Map<String, Value>) {
    for (key, value) in value.as_object().into_iter().flatten() {
        if UNREAD_METADATA.contains(&key.as_str()) {
            continue;
        }
        let path = join("metadata", key);
        if key == "annotations" {
            for (name, value) in value.as_object().into_iter().flatten().filter(|(name, _)| *name != LAST_APPLIED) {
                field(&join(&path, name), name, value, out);
            }
        } else {
            field(&path, key, value, out);
        }
    }
}

/// `path` with `key` added, in brackets when it isn't a plain field name (`metadata.labels[app.kubernetes.io/name]`).
fn join(path: &str, key: &str) -> String {
    let plain = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if plain { format!("{path}.{key}") } else { format!("{path}[{key}]") }
}

/// Adds what is at `path`, whose last field or item is called `name`.
fn field(path: &str, name: &str, value: &Value, out: &mut Map<String, Value>) {
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            // `{name: DB_PASSWORD, value: …}`: the value is what its name says, not what its key does.
            let named = fields.get("name").and_then(Value::as_str);
            for (key, value) in fields {
                let name = if key == "value" { named.unwrap_or(name) } else { key };
                field(&join(path, key), name, value, out);
            }
        }
        Value::Array(items) if items.iter().any(|item| item.is_object() || item.is_array()) => {
            let names = item_names(items);
            for (index, item) in items.iter().enumerate() {
                let item_name = names.as_ref().map_or_else(|| index.to_string(), |names| names[index].clone());
                field(&format!("{path}[{item_name}]"), name, item, out);
            }
        }
        Value::Array(items) => {
            out.insert(path.to_owned(), json!(Value::Array(list(name, items)).to_string()));
        }
        Value::Object(_) => {
            out.insert(path.to_owned(), json!("{}"));
        }
        Value::String(text) => {
            out.insert(path.to_owned(), json!(written(name, text)));
        }
        scalar => {
            out.insert(path.to_owned(), scalar.clone());
        }
    }
}

/// What names each item of a list: the first of [`ITEM_NAMES`] that every item has and that tells them all apart.
fn item_names(items: &[Value]) -> Option<Vec<String>> {
    ITEM_NAMES.iter().find_map(|field| {
        let names: Option<Vec<String>> = items
            .iter()
            .map(|item| match item.get(field)? {
                Value::String(name) if !name.is_empty() => Some(name.clone()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            })
            .collect();
        names.filter(|names| names.iter().collect::<BTreeSet<_>>().len() == names.len())
    })
}

/// A list of plain values, such as a command's arguments: one that follows a secret-sounding flag (`--token`, `…`) is
/// replaced too.
fn list(name: &str, items: &[Value]) -> Vec<Value> {
    let mut flagged = false;
    items
        .iter()
        .map(|item| {
            let Some(text) = item.as_str() else {
                flagged = false;
                return item.clone();
            };
            let replaced = if flagged && !text.starts_with('-') && !refers(text) {
                SENSITIVE.to_owned()
            } else {
                written(name, text)
            };
            flagged = text.starts_with('-') && !text.contains('=') && sensitive_name(text);
            json!(replaced)
        })
        .collect()
}

/// A text as written, without its secrets: all of it under a secret-sounding `name`, else the passwords of its URLs
/// and its secret-sounding settings. One of several lines, or a very long one, is its size and digest.
fn written(name: &str, text: &str) -> String {
    if text.is_empty() || refers(text) {
        return text.to_owned();
    }
    if sensitive_name(name) {
        return SENSITIVE.to_owned();
    }
    let lines = text.trim_end().lines().count();
    if lines > 1 || text.chars().count() > LONGEST_TEXT {
        let digest = &sha256(text)[..DIGEST_LENGTH];
        return if lines > 1 {
            format!("({lines} lines, sha256 {digest})")
        } else {
            format!("({} characters, sha256 {digest})", text.chars().count())
        };
    }
    let text = URL_PASSWORD.replace_all(text, |found: &Captures| {
        if refers(&found[2]) {
            found[0].to_owned()
        } else {
            format!("{}:{SENSITIVE}@", &found[1])
        }
    });
    SETTING
        .replace_all(&text, |found: &Captures| {
            if sensitive_name(&found[1]) && !refers(&found[2]) {
                format!("{}={SENSITIVE}", &found[1])
            } else {
                found[0].to_owned()
            }
        })
        .into_owned()
}

/// Whether a text only refers to a variable, `$(PASSWORD)` or `${PASSWORD}`, rather than being a value.
fn refers(text: &str) -> bool {
    let inner = text
        .strip_prefix("$(")
        .and_then(|rest| rest.strip_suffix(')'))
        .or_else(|| text.strip_prefix("${").and_then(|rest| rest.strip_suffix('}')));
    inner.is_some_and(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)))
}

/// Whether a name says it holds a secret (`DB_PASSWORD`, `apiToken`, `signing_key`, `tls.key`), but not one that only
/// identifies or describes one (`secretName`, `token_url`, `topologyKey`).
fn sensitive_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let plain = lower.replace(['_', '-', '.'], "");
    let holds = [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "credential",
        "connectionstring",
        "apikey",
        "privatekey",
        "accesskey",
        "encryptionkey",
        "signingkey",
    ]
    .iter()
    .any(|word| plain.contains(word))
        || (["_key", "-key", ".key"].iter().any(|end| lower.ends_with(end)) && !plain.ends_with("publickey"));
    let describes = [
        "name", "names", "ref", "id", "path", "file", "dir", "url", "uri", "type", "ttl", "seconds", "minutes", "enabled", "policy",
    ]
    .iter()
    .any(|end| plain.ends_with(end));
    holds && !describes
}

#[cfg(test)]
mod tests {
    use super::{SENSITIVE, sensitive_name, values, written};
    use crate::object::Object;
    use serde_json::{Map, Value, json};

    fn read(value: Value) -> Map<String, Value> {
        values(&Object::read(&value, None, "a.yaml", None).unwrap())
    }

    #[test]
    fn names_that_hold_secrets_are_told_from_those_that_describe_them() {
        for name in [
            "DB_PASSWORD",
            "apiToken",
            "signing_key",
            "tls.key",
            "AWS_SECRET_ACCESS_KEY",
            "--token",
        ] {
            assert!(sensitive_name(name), "{name}");
        }
        for name in [
            "secretName",
            "token_url",
            "topologyKey",
            "key",
            "public_key",
            "LOG_LEVEL",
            "PASSWORD_FILE",
        ] {
            assert!(!sensitive_name(name), "{name}");
        }
    }

    #[test]
    fn secrets_inside_a_text_are_replaced_and_references_to_variables_kept() {
        assert_eq!(
            written("url", "postgres://app:hunter2@db:5432/shop"),
            format!("postgres://app:{SENSITIVE}@db:5432/shop")
        );
        assert_eq!(
            written("url", "postgres://app:$(DB_PASSWORD)@db/shop"),
            "postgres://app:$(DB_PASSWORD)@db/shop"
        );
        assert_eq!(
            written("command", "run --token=abc123 --port=80"),
            format!("run --token={SENSITIVE} --port=80")
        );
        assert_eq!(written("DB_PASSWORD", "$(FROM_VAULT)"), "$(FROM_VAULT)");
        assert_eq!(written("image", "registry:5000/api@sha256:abc"), "registry:5000/api@sha256:abc");
    }

    #[test]
    fn a_secret_shows_its_keys_and_never_its_values() {
        let secret = read(json!({
            "apiVersion": "v1", "kind": "Secret", "type": "Opaque",
            "metadata": {"name": "db", "annotations": {
                "kubectl.kubernetes.io/last-applied-configuration": "{\"data\":{\"host\":\"bmV2ZXI=\"}}", "team": "data"}},
            "data": {"host": "bmV2ZXI="}, "stringData": {"user.name": "never"}
        }));
        assert_eq!(
            Value::Object(secret),
            json!({"type": "Opaque", "metadata.annotations.team": "data", "data.host": SENSITIVE, "stringData[user.name]": SENSITIVE})
        );
    }

    #[test]
    fn items_are_keyed_by_what_names_them_where_that_tells_them_apart() {
        let pod = read(json!({
            "apiVersion": "v1", "kind": "Pod", "metadata": {"name": "api"}, "status": {"phase": "Running"},
            "spec": {"containers": [{
                "name": "api", "image": "api:1", "args": ["--token", "abc123", "--verbose"],
                "env": [{"name": "DB_PASSWORD", "value": "hunter2"}, {"name": "LOG_LEVEL", "value": "info"}],
                "volumeMounts": [{"name": "config", "mountPath": "/etc/a"}, {"name": "config", "mountPath": "/etc/b"}],
                "securityContext": {}
            }], "tolerations": [{"operator": "Exists"}]}
        }));
        assert_eq!(pod["spec.containers[api].image"], "api:1");
        assert_eq!(
            pod["spec.containers[api].args"],
            format!("[\"--token\",\"{SENSITIVE}\",\"--verbose\"]")
        );
        assert_eq!(pod["spec.containers[api].env[DB_PASSWORD].value"], SENSITIVE);
        assert_eq!(pod["spec.containers[api].env[LOG_LEVEL].value"], "info");
        // One volume mounted twice is told apart by where.
        assert_eq!(pod["spec.containers[api].volumeMounts[/etc/b].name"], "config");
        assert_eq!(pod["spec.containers[api].securityContext"], "{}");
        assert_eq!(pod["spec.tolerations[0].operator"], "Exists");
        assert!(!pod.keys().any(|key| key.starts_with("status")));
    }

    #[test]
    fn a_text_of_several_lines_is_its_size_and_digest() {
        let config =
            |text: &str| read(json!({"apiVersion": "v1", "kind": "ConfigMap", "metadata": {"name": "c"}, "data": {"app.ini": text}}));
        let one = config("a = 1\npassword = hunter2\n")["data[app.ini]"].as_str().unwrap().to_owned();
        assert!(one.starts_with("(2 lines, sha256 ") && !one.contains("hunter2"), "{one}");
        assert_ne!(config("a = 2\npassword = hunter2\n")["data[app.ini]"], json!(one));
        assert_eq!(config("a = 1")["data[app.ini]"], "a = 1");
    }
}
