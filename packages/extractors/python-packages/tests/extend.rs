//! The library composed as a team's extension would compose it: the default passes plus a convention of its own. A uv
//! workspace's members record their owning team in `[tool.acme]`, and the company serves its own packages from a
//! private index. A pass after `graph` draws each member's owner and marks the index's packages as internal, while
//! every other package, every relationship and the metadata stay as the built-in draws them.

use projections_extractor_python_packages::{Database, PASS_GRAPH, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{Context, repository_files, testing};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The company's private index, as `uv.lock` names a package's source.
const INDEX: &str = "https://pypi.acme.test/simple";

/// The team's convention: a member's owner, and the private index's packages as internal.
fn ownership() -> Pass {
    Pass::new("acme-ownership", |database: &mut Database| {
        let mut marks: BTreeMap<String, Value> = BTreeMap::new();
        for entity in &database.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            let owner = database
                .project(id)
                .and_then(|project| project.document.as_ref())
                .and_then(|document| document["tool"]["acme"]["team"].as_str());
            if let Some(owner) = owner {
                marks.insert(id.to_owned(), json!({"owner": owner}));
            } else if database.locked(id).is_some_and(|package| package.source.as_deref() == Some(INDEX)) {
                marks.insert(id.to_owned(), json!({"internal": true}));
            }
        }
        for entity in &mut database.entities {
            let Some(Value::Object(mark)) = entity["id"].as_str().and_then(|id| marks.get(id)) else {
                continue;
            };
            for (field, value) in mark {
                entity["data"][field] = value.clone();
            }
        }
        Ok(())
    })
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const LOCKFILE: &str = r#"version = 1
requires-python = ">=3.12"

[manifest]
members = ["billing", "web"]

[[package]]
name = "billing"
version = "0.1.0"
source = { editable = "packages/billing" }
dependencies = [{ name = "ledger" }]

[package.metadata]
requires-dist = [{ name = "ledger", specifier = ">=2" }]

[[package]]
name = "ledger"
version = "2.3.1"
source = { registry = "https://pypi.acme.test/simple" }
dependencies = [{ name = "httpx" }]

[[package]]
name = "httpx"
version = "0.28.1"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "web"
version = "0.1.0"
source = { editable = "packages/web" }
dependencies = [{ name = "billing" }, { name = "httpx" }]

[package.metadata]
requires-dist = [{ name = "billing", editable = "packages/billing" }, { name = "httpx", specifier = ">=0.27" }]
"#;

/// A uv workspace whose `billing` member uses the private `ledger` package, and whose `web` member uses `billing`.
fn workspace(root: &Path) {
    write(root, "pyproject.toml", "[tool.uv.workspace]\nmembers = [\"packages/*\"]\n");
    write(
        root,
        "packages/billing/pyproject.toml",
        "[project]\nname = \"billing\"\nversion = \"0.1.0\"\ndependencies = [\"ledger>=2\"]\n\n[tool.acme]\nteam = \"payments\"\n",
    );
    write(
        root,
        "packages/web/pyproject.toml",
        "[project]\nname = \"web\"\nversion = \"0.1.0\"\ndependencies = [\"billing\", \"httpx>=0.27\"]\n\n[tool.acme]\nteam = \"storefront\"\n\n[tool.uv.sources]\nbilling = { workspace = true }\n",
    );
    write(root, "uv.lock", LOCKFILE);
}

fn context(root: &Path) -> Context {
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "python", "extractor": {"command": ["acme-python"]}, "inputs": {}});
    testing::context(root, definition).with_files(files)
}

fn run(root: &Path, passes: Passes) -> anyhow::Result<Value> {
    testing::extract(&context(root), |cx| extract(cx, passes))
}

fn entity<'a>(extraction: &'a Value, id: &str) -> &'a Value {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("no entity {id} in {}", extraction["entities"]))
}

#[test]
fn a_pass_after_graph_draws_owners_and_internal_packages_and_keeps_the_built_in_s_graph() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    workspace(root);

    let builtin = run(root, defaults()).unwrap();
    let extended = run(root, defaults().after(PASS_GRAPH, [ownership()])).unwrap();

    assert_eq!(entity(&extended, "project:billing")["data"]["owner"], "payments");
    assert_eq!(entity(&extended, "project:web")["data"]["owner"], "storefront");
    assert!(entity(&builtin, "project:billing")["data"].get("owner").is_none());
    assert_eq!(
        entity(&extended, "package:ledger")["data"],
        json!({"version": "2.3.1", "source": INDEX, "internal": true})
    );

    // Everything else is the built-in's.
    assert_eq!(entity(&extended, "package:httpx"), entity(&builtin, "package:httpx"));
    assert_eq!(
        extended["entities"].as_array().unwrap().len(),
        builtin["entities"].as_array().unwrap().len()
    );
    assert_eq!(extended["relationships"], builtin["relationships"]);
    assert_eq!(extended["metadata"], builtin["metadata"]);
}

#[test]
fn a_composition_naming_a_missing_pass_fails() {
    let directory = tempfile::tempdir().unwrap();
    workspace(directory.path());
    let error = run(directory.path(), defaults().before("resolve", [ownership()])).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("`resolve`"), "{message}");
    assert!(message.contains("projects, lockfile, graph"), "{message}");
}
