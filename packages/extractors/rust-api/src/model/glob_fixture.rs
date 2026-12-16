//! A facade crate's rustdoc JSON and its builder crate's, as rustdoc writes
//! them for `tests/fixtures/glob-reexport`, and a facade that re-exports a
//! sibling crate's items by name, as for `tests/fixtures/named-reexport`, cut
//! down to what's tested. Item IDs repeat across documents, as they do in real
//! ones.

use serde_json::{Value, json};

pub(crate) fn item(id: u64, name: Option<&str>, inner: Value) -> Value {
    json!({"id": id, "crate_id": 0, "name": name, "span": null, "visibility": "public", "attrs": [], "inner": inner})
}

pub(crate) fn module(id: u64, name: &str, is_crate: bool, items: &[u64]) -> Value {
    item(
        id,
        Some(name),
        json!({"module": {"is_crate": is_crate, "items": items, "is_stripped": false}}),
    )
}

pub(crate) fn unit_struct(id: u64, name: &str) -> Value {
    let generics = json!({"params": [], "where_predicates": []});
    item(
        id,
        Some(name),
        json!({"struct": {"kind": "unit", "generics": generics, "impls": []}}),
    )
}

pub(crate) fn function(id: u64, name: &str, inputs: Value) -> Value {
    item(
        id,
        Some(name),
        json!({"function": {"sig": {"inputs": inputs, "output": null, "is_c_variadic": false},
            "generics": {"params": [], "where_predicates": []},
            "header": {"is_const": false, "is_unsafe": false, "is_async": false, "abi": "Rust"}, "has_body": true}}),
    )
}

pub(crate) fn import(id: u64, source: &str, name: &str, target: u64, is_glob: bool) -> Value {
    item(
        id,
        None,
        json!({"use": {"source": source, "name": name, "id": target, "is_glob": is_glob}}),
    )
}

pub(crate) fn document(root: u64, items: Vec<Value>, paths: Value, external_crates: Value) -> Value {
    let index: serde_json::Map<String, Value> = items.into_iter().map(|item| (item["id"].to_string(), item)).collect();
    json!({"format_version": 61, "crate_version": "0.1.0", "root": root, "index": index, "paths": paths, "external_crates": external_crates})
}

/// [`inner`], as the facade's crate `facade_inner`.
pub(crate) fn dependency() -> super::Dependency {
    super::Dependency {
        document: inner(),
        names: vec![(0, "facade_inner".to_owned())],
    }
}

/// `pub use inner::*; pub use inner::Command; pub fn parse()`, with `inner` the crate `facade_inner`.
pub(crate) fn facade() -> Value {
    document(
        0,
        vec![
            module(0, "facade", true, &[1, 2, 3]),
            import(1, "inner", "inner", 10, true),
            import(2, "inner::Command", "Command", 11, false),
            function(3, "parse", json!([])),
        ],
        json!({
            "0": {"crate_id": 0, "path": ["facade"], "kind": "module"},
            "3": {"crate_id": 0, "path": ["facade", "parse"], "kind": "function"},
            "10": {"crate_id": 20, "path": ["facade_inner"], "kind": "module"},
            "11": {"crate_id": 20, "path": ["facade_inner", "Command"], "kind": "struct"}
        }),
        json!({"20": {"name": "facade_inner"}}),
    )
}

/// `pub use serve::{Limiter, Status};`, with `serve` the workspace crate `facade_serve`
/// and `Status` from the registry crate `http`.
pub(crate) fn named_facade() -> Value {
    document(
        0,
        vec![
            module(0, "facade", true, &[1, 2]),
            import(1, "serve::Limiter", "Limiter", 10, false),
            import(2, "http::Status", "Status", 11, false),
        ],
        json!({
            "0": {"crate_id": 0, "path": ["facade"], "kind": "module"},
            "10": {"crate_id": 20, "path": ["facade_serve", "limit", "Limiter"], "kind": "struct"},
            "11": {"crate_id": 21, "path": ["http", "Status"], "kind": "struct"}
        }),
        json!({"20": {"name": "facade_serve"}, "21": {"name": "http"}}),
    )
}

/// `mod limit { pub struct Limiter; } pub use limit::Limiter;`.
pub(crate) fn serve() -> Value {
    let mut limit = module(1, "limit", false, &[3]);
    limit["visibility"] = json!("default");
    document(
        0,
        vec![
            module(0, "facade_serve", true, &[1, 2]),
            limit,
            import(2, "limit::Limiter", "Limiter", 3, false),
            unit_struct(3, "Limiter"),
        ],
        json!({
            "0": {"crate_id": 0, "path": ["facade_serve"], "kind": "module"},
            "1": {"crate_id": 0, "path": ["facade_serve", "limit"], "kind": "module"},
            "3": {"crate_id": 0, "path": ["facade_serve", "limit", "Limiter"], "kind": "struct"}
        }),
        json!({}),
    )
}

/// [`serve`], also with `pub use http::*;`.
pub(crate) fn serve_over_http() -> Value {
    let mut serve = serve();
    serve["index"]["5"] = import(5, "http", "http", 30, true);
    serve["index"]["0"]["inner"]["module"]["items"] = json!([1, 2, 5]);
    serve["paths"]["30"] = json!({"crate_id": 21, "path": ["http"], "kind": "module"});
    serve["external_crates"] = json!({"21": {"name": "http"}});
    serve
}

/// The registry crate `http`: `pub struct Status;`.
pub(crate) fn http() -> Value {
    document(
        0,
        vec![module(0, "http", true, &[1]), unit_struct(1, "Status")],
        json!({
            "0": {"crate_id": 0, "path": ["http"], "kind": "module"},
            "1": {"crate_id": 0, "path": ["http", "Status"], "kind": "struct"}
        }),
        json!({}),
    )
}

/// `pub mod builder { pub struct Arg; pub struct ArgGroup; } pub use builder::Arg;
/// pub struct Command; pub fn parse(name: &str)`.
pub(crate) fn inner() -> Value {
    document(
        0,
        vec![
            module(0, "facade_inner", true, &[1, 2, 4, 5]),
            module(1, "builder", false, &[3, 6]),
            import(2, "builder::Arg", "Arg", 3, false),
            unit_struct(3, "Arg"),
            unit_struct(4, "Command"),
            function(5, "parse", json!([["name", {"primitive": "str"}]])),
            unit_struct(6, "ArgGroup"),
        ],
        json!({
            "0": {"crate_id": 0, "path": ["facade_inner"], "kind": "module"},
            "1": {"crate_id": 0, "path": ["facade_inner", "builder"], "kind": "module"},
            "3": {"crate_id": 0, "path": ["facade_inner", "builder", "Arg"], "kind": "struct"},
            "4": {"crate_id": 0, "path": ["facade_inner", "Command"], "kind": "struct"},
            "5": {"crate_id": 0, "path": ["facade_inner", "parse"], "kind": "function"},
            "6": {"crate_id": 0, "path": ["facade_inner", "builder", "ArgGroup"], "kind": "struct"}
        }),
        json!({}),
    )
}
