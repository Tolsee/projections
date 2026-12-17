//! An object's fields as values, one per path, with the secrets Projections never copies replaced.

use crate::object::Object;
use projections_extractor_sdk::sha256;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// What a value Projections never copies reads.
pub const SENSITIVE: &str = "(sensitive value)";

/// What a value reads that differs each time its chart is rendered.
pub const UNSTABLE: &str = "(differs on every render)";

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
/// What names a value in a text: a setting (`PASSWORD=`, `--token=`), or a flag and the space after it (`--token `).
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Za-z0-9_.-]+)(=|\s+)").expect("valid pattern"));
/// A word as a shell reads it: quoted, escaped and plain parts, in a row. A quote nothing closes runs to the end.
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(?:\\"[^"]*"|\\'[^']*'|"(?:\\.|[^"\\])*(?:"|$)|'[^']*(?:'|$)|\\.|[^\s;&"'\\])+"#).expect("valid pattern")
});

/// The lists of named items whose order Kubernetes gives a meaning: it runs init containers one after another, and a
/// variable refers only to those before it.
const ORDERED_LISTS: [&str; 2] = ["initContainers", "env"];

/// The fields of an object as values, keyed by their path: `spec.replicas`,
/// `spec.template.spec.containers[api].image`. An item of a list is keyed by what names it (its name, key, path or
/// port) where that tells every item apart, else by its position, so adding a container leaves the others' keys alone.
/// A list of plain values is one value. Where the order of named items means something, or may (a custom resource's),
/// the list itself is a value too: its items' names, in order. Its identity, its status and what a cluster writes are left out, as are a
/// Secret's values and literals under secret-sounding names ([`SENSITIVE`]).
pub fn values(object: &Object) -> Map<String, Value> {
    let mut out = Map::new();
    let ordered = Ordered(!object.builtin());
    let secret = object.kind() == "Secret" && object.group().is_empty();
    for (key, value) in object.value.as_object().into_iter().flatten() {
        match key.as_str() {
            "apiVersion" | "kind" | "status" => {}
            "metadata" => metadata(value, ordered, &mut out),
            "data" | "stringData" if secret => {
                for name in value.as_object().into_iter().flatten().map(|(name, _)| name) {
                    out.insert(join(key, name), json!(SENSITIVE));
                }
            }
            _ => field(key, key, value, ordered, &mut out),
        }
    }
    out
}

/// Which lists of named items keep their order: every one, or only Kubernetes' own that have a meaningful one.
#[derive(Clone, Copy)]
struct Ordered(bool);

impl Ordered {
    fn keeps(self, list: &str, items: &[Value]) -> bool {
        // Without a variable that refers to another, the order of variables changes nothing.
        let refers = || {
            items
                .iter()
                .any(|item| item["value"].as_str().is_some_and(|text| text.contains("$(")))
        };
        items.len() > 1 && (self.0 || (ORDERED_LISTS.contains(&list) && (list != "env" || refers())))
    }
}

fn metadata(value: &Value, ordered: Ordered, out: &mut Map<String, Value>) {
    for (key, value) in value.as_object().into_iter().flatten() {
        if UNREAD_METADATA.contains(&key.as_str()) {
            continue;
        }
        let path = join("metadata", key);
        if key == "annotations" {
            for (name, value) in value.as_object().into_iter().flatten().filter(|(name, _)| *name != LAST_APPLIED) {
                field(&join(&path, name), name, value, ordered, out);
            }
        } else {
            field(&path, key, value, ordered, out);
        }
    }
}

/// `path` with `key` added, in brackets when it isn't a plain field name (`metadata.labels[app.kubernetes.io/name]`).
fn join(path: &str, key: &str) -> String {
    let plain = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if plain { format!("{path}.{key}") } else { format!("{path}[{key}]") }
}

/// Adds what is at `path`, whose last field or item is called `name`.
fn field(path: &str, name: &str, value: &Value, ordered: Ordered, out: &mut Map<String, Value>) {
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            // `{name: DB_PASSWORD, value: …}`: the value is what its name says, not what its key does.
            let named = fields.get("name").and_then(Value::as_str);
            for (key, value) in fields {
                let name = if key == "value" { named.unwrap_or(name) } else { key };
                field(&join(path, key), name, value, ordered, out);
            }
        }
        Value::Array(items) if items.iter().any(|item| item.is_object() || item.is_array()) => {
            let names = item_names(items);
            if let Some(names) = names.as_ref().filter(|_| ordered.keeps(name, items)) {
                out.insert(path.to_owned(), json!(json!(names).to_string()));
            }
            for (index, item) in items.iter().enumerate() {
                let item_name = names.as_ref().map_or_else(|| index.to_string(), |names| names[index].clone());
                field(&format!("{path}[{item_name}]"), name, item, ordered, out);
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
        // YAML reads an unquoted `password: 123456` as a number.
        Value::Number(_) if sensitive_name(name) => {
            out.insert(path.to_owned(), json!(SENSITIVE));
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
                let secret = item.is_number() && (flagged || sensitive_name(name));
                flagged = false;
                return if secret { json!(SENSITIVE) } else { item.clone() };
            };
            let replaced = if flagged && !text.starts_with('-') && !refers(text) {
                SENSITIVE.to_owned()
            } else {
                written(name, text)
            };
            flagged = text.starts_with('-') && !text.contains(|c: char| c == '=' || c.is_whitespace()) && sensitive_name(text);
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
    without_named_secrets(&text)
}

/// `text` without the values of its secret-sounding settings and flags, those of a command quoted inside it included.
fn without_named_secrets(text: &str) -> String {
    let mut out = String::new();
    let (mut copied, mut at) = (0, 0);
    while let Some(found) = NAMED.captures_at(text, at) {
        let (name, start) = (&found[1], found.get_match().end());
        // Only the name is passed, so a name inside the value of another is found too.
        at = start;
        if !sensitive_name(name) || (&found[2] != "=" && !name.starts_with('-')) {
            continue;
        }
        let rest = &text[start..quote_end(text, start)];
        let Some(word) = WORD.find(rest) else { continue };
        let flag = &found[2] != "=" && word.as_str().starts_with('-');
        if flag || refers(unquoted(word.as_str())) {
            continue;
        }
        out.push_str(&text[copied..start]);
        out.push_str(SENSITIVE);
        (copied, at) = (start + word.end(), start + word.end());
    }
    out + &text[copied..]
}

/// Where the quotes that `at` is inside end, or the end of `text` when it is in none.
fn quote_end(text: &str, at: usize) -> usize {
    let mut open = None;
    let mut escaped = false;
    for (index, c) in text.char_indices() {
        if index >= at && open.is_none() {
            break;
        }
        if escaped {
            escaped = false;
        } else if c == '\\' && open != Some('\'') {
            escaped = true;
        } else if open == Some(c) {
            if index >= at {
                return index;
            }
            open = None;
        } else if open.is_none() && (c == '"' || c == '\'') {
            open = Some(c);
        }
    }
    text.len()
}

/// A word without the quotes around it.
fn unquoted(word: &str) -> &str {
    word.trim_matches(['"', '\'', '\\'])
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
    fn secrets_in_a_shell_command_are_replaced_however_they_are_written() {
        for (command, expected) in [
            (r#"app --token="hunter2" --port=80"#, "app --token=* --port=80"),
            ("app --token='hunter 2' run", "app --token=* run"),
            (r#"app --token="hunter\"2 x" run"#, "app --token=* run"),
            (r#"sh -c "app --token=\"hunter 2\" run""#, r#"sh -c "app --token=* run""#),
            (r#"app --token="hunter2 never closed"#, "app --token=*"),
            (r#"app --token=hunter"2 x"'y' run"#, "app --token=* run"),
            ("app --password hunter2 --verbose", "app --password * --verbose"),
            ("app --password  'hunter 2' run", "app --password  * run"),
            ("app --verbose --password hunter2", "app --verbose --password *"),
            ("app --user me --password hunter2", "app --user me --password *"),
            ("sh -c 'app --password hunter2'", "sh -c 'app --password *'"),
            (
                "DB_PASSWORD=\"hunter2\" app && app -token hunter2; ls",
                "DB_PASSWORD=* app && app -token *; ls",
            ),
            (
                "sh -c 'app --password hunter2' && echo 'done'",
                "sh -c 'app --password *' && echo 'done'",
            ),
            (r#"RUN="app --token=hunter2 x" go"#, r#"RUN="app --token=* x" go"#),
            ("é --password hunter2", "é --password *"),
            ("app --password --verbose", "app --password --verbose"),
            ("app --password \"$(DB_PASSWORD)\"", "app --password \"$(DB_PASSWORD)\""),
            ("app --token=\"$(TOKEN)\"", "app --token=\"$(TOKEN)\""),
            ("app --token-file /run/token --name x", "app --token-file /run/token --name x"),
        ] {
            assert_eq!(written("command", command), expected.replace('*', SENSITIVE), "{command}");
        }
    }

    #[test]
    fn a_number_under_a_secret_sounding_name_is_replaced_and_a_switch_kept() {
        let widget = read(json!({
            "apiVersion": "example.com/v1", "kind": "Widget", "metadata": {"name": "w"},
            "spec": {"password": 123_456, "tokens": [123_456, 1.5], "args": ["--pin-token", 123_456, 7],
                "replicas": 3, "tokenTtlSeconds": 60, "automountServiceAccountToken": false}
        }));
        assert_eq!(
            Value::Object(widget),
            json!({
                "spec.password": SENSITIVE, "spec.tokens": format!("[\"{SENSITIVE}\",\"{SENSITIVE}\"]"),
                "spec.args": format!("[\"--pin-token\",\"{SENSITIVE}\",7]"),
                "spec.replicas": 3, "spec.tokenTtlSeconds": 60, "spec.automountServiceAccountToken": false
            })
        );
    }

    #[test]
    fn named_items_keep_their_order_only_where_it_means_something() {
        let pod = |init: [&str; 2], env: Value| {
            let init = init.map(|name| json!({"name": name}));
            read(json!({"apiVersion": "v1", "kind": "Pod", "metadata": {"name": "p"},
                "spec": {"initContainers": init, "containers": [{"name": "a", "env": env}, {"name": "b"}]}}))
        };
        let plain = json!([{"name": "A", "value": "1"}, {"name": "B", "value": "2"}]);
        let migrate_first = pod(["migrate", "seed"], plain.clone());
        assert_eq!(migrate_first["spec.initContainers"], "[\"migrate\",\"seed\"]");
        assert_eq!(migrate_first["spec.initContainers[seed].name"], "seed");
        assert_ne!(migrate_first, pod(["seed", "migrate"], plain));
        // Containers run together, and these variables don't refer to one another.
        assert!(!migrate_first.contains_key("spec.containers"));
        assert!(!migrate_first.contains_key("spec.containers[a].env"));
        let expanded = pod(
            ["migrate", "seed"],
            json!([{"name": "HOST", "value": "db"}, {"name": "URL", "value": "db://$(HOST)"}]),
        );
        assert_eq!(expanded["spec.containers[a].env"], "[\"HOST\",\"URL\"]");
        // What order means in a custom resource is its controller's to say.
        let task = read(json!({"apiVersion": "tekton.dev/v1", "kind": "Task", "metadata": {"name": "t"},
            "spec": {"steps": [{"name": "build"}, {"name": "push"}]}}));
        assert_eq!(task["spec.steps"], "[\"build\",\"push\"]");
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
