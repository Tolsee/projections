//! The library composed as a team's extension would compose it: the default passes plus a convention of its own. An
//! umbrella's applications record their owning team in `project/0` (`acme: [owner: "payments"]`), and the company
//! publishes its own packages in its Hex organization. A pass after `graph` draws each application's owner and marks
//! the organization's packages as internal, while every other package, every relationship and the metadata stay as the
//! built-in draws them.

use projections_extractor_mix::{Database, PASS_GRAPH, Pass, Passes, Term, defaults, extract};
use projections_extractor_sdk::{Context, repository_files, testing};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The company's Hex organization, as `mix.lock` names its repository.
const ORGANIZATION: &str = "hexpm:acme";

/// The team's convention: an application's owner, and the organization's packages as internal.
fn ownership() -> Pass {
    Pass::new("acme-ownership", |database: &mut Database| {
        let mut marks: BTreeMap<String, Value> = BTreeMap::new();
        for entity in &database.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            let owner = database
                .project(id)
                .and_then(|project| project.definition.as_ref())
                .and_then(|definition| definition.get("acme"))
                .and_then(|acme| acme.get("owner"))
                .and_then(Term::string);
            if let Some(owner) = owner {
                marks.insert(id.to_owned(), json!({"owner": owner}));
            } else if database
                .locked(id)
                .is_some_and(|package| package.source.as_deref() == Some(ORGANIZATION))
            {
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

fn application(app: &str, owner: &str, deps: &str) -> String {
    format!(
        "defmodule App.MixProject do\n  def project do\n    [app: :{app}, version: \"0.1.0\", acme: [owner: \"{owner}\"], deps: deps()]\n  end\n\n  defp deps do\n    {deps}\n  end\nend\n"
    )
}

/// An umbrella whose `billing` application uses the organization's `ledger` package and Jason, and whose `web`
/// application uses `billing`.
fn umbrella(root: &Path) {
    write(
        root,
        "mix.exs",
        "defmodule Shop.MixProject do\n  def project do\n    [apps_path: \"apps\", deps: []]\n  end\nend\n",
    );
    write(
        root,
        "apps/billing/mix.exs",
        &application(
            "billing",
            "payments",
            "[{:ledger, \"~> 2.0\", organization: \"acme\"}, {:jason, \"~> 1.4\"}]",
        ),
    );
    write(
        root,
        "apps/web/mix.exs",
        &application("web", "storefront", "[{:billing, in_umbrella: true}]"),
    );
    write(
        root,
        "mix.lock",
        "%{\n  \"jason\": {:hex, :jason, \"1.4.4\", \"a\", [:mix], [], \"hexpm\", \"b\"},\n  \"ledger\": {:hex, :ledger, \"2.3.1\", \"c\", [:mix], [{:jason, \"~> 1.4\", [hex: :jason, repo: \"hexpm\", optional: false]}], \"hexpm:acme\", \"d\"},\n}\n",
    );
}

fn context(root: &Path) -> Context {
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "mix", "extractor": {"command": ["acme-mix"]}, "inputs": {}});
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
        .unwrap_or_else(|| panic!("no entity {id}"))
}

#[test]
fn a_pass_after_graph_draws_owners_and_internal_packages_and_keeps_the_built_in_s_graph() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    umbrella(root);

    let builtin = run(root, defaults()).unwrap();
    let extended = run(root, defaults().after(PASS_GRAPH, [ownership()])).unwrap();

    assert_eq!(entity(&extended, "project:billing")["data"]["owner"], "payments");
    assert_eq!(entity(&extended, "project:web")["data"]["owner"], "storefront");
    assert!(entity(&builtin, "project:billing")["data"].get("owner").is_none());
    assert_eq!(
        entity(&extended, "package:ledger")["data"],
        json!({"version": "2.3.1", "source": "hexpm:acme", "managers": ["mix"], "internal": true})
    );

    // Everything else is the built-in's.
    assert_eq!(entity(&extended, "package:jason"), entity(&builtin, "package:jason"));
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
    umbrella(directory.path());
    let error = run(directory.path(), defaults().before("resolve", [ownership()])).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("`resolve`"), "{message}");
    assert!(message.contains("projects, lockfile, graph"), "{message}");
}
