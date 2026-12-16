//! The library composed as a team's extension would compose it: the default passes plus a convention of its own. A team
//! publishes its own gems on a private gem server and records which team owns each in `.gem-owners`; a pass after
//! `graph` marks those gems as internal, with their owner, while every other gem, relationship and the metadata stay as
//! the built-in draws them.

use projections_extractor_bundler::{Database, PASS_GRAPH, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{Context, repository_files, testing};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The team's private gem server.
const SERVER: &str = "https://gems.acme.test/";

const LOCKFILE: &str = "GEM
  remote: https://gems.acme.test/
  specs:
    acme-auth (3.2.0)
      jwt (~> 2.8)
    ledger-client (1.4.1)
      acme-auth (~> 3.0)

GEM
  remote: https://rubygems.org/
  specs:
    jwt (2.8.2)
    rack (3.1.7)

PLATFORMS
  ruby

DEPENDENCIES
  ledger-client (~> 1.4)
  rack

BUNDLED WITH
   2.5.18
";

/// `.gem-owners`: each internal gem and the team that owns it.
const OWNERS: &str = "# gem team\nacme-auth identity\nledger-client payments\n";

/// The team's convention: a gem from its own server is internal, owned by the team `.gem-owners` names.
fn ownership() -> Pass {
    Pass::new("acme-ownership", |database: &mut Database| {
        // Only a lockfile locks gems from a server; a revision without one (before the project) is left as it is.
        if database.lockfile.is_none() {
            return Ok(());
        }
        let owners: BTreeMap<String, String> = database
            .cx
            .read_source(".gem-owners")?
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once(' '))
            .map(|(gem, team)| (gem.to_owned(), team.trim().to_owned()))
            .collect();
        let mut marks = BTreeMap::new();
        for entity in &database.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            let Some((spec, source)) = database.locked(id) else { continue };
            if source.remotes.iter().any(|remote| remote == SERVER) {
                marks.insert(id.to_owned(), owners.get(&spec.name).cloned());
            }
        }
        for entity in &mut database.entities {
            let Some(owner) = entity["id"].as_str().and_then(|id| marks.get(id)) else {
                continue;
            };
            entity["data"]["internal"] = json!(true);
            if let Some(owner) = owner {
                entity["data"]["owner"] = json!(owner);
            }
        }
        Ok(())
    })
}

fn context(root: &Path) -> Context {
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "gems", "extractor": {"command": ["acme-gems"]}, "inputs": {}});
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
fn a_pass_after_graph_marks_the_team_s_own_gems_and_keeps_the_built_in_s_graph() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("Gemfile.lock"), LOCKFILE).unwrap();
    fs::write(root.join(".gem-owners"), OWNERS).unwrap();

    let builtin = run(root, defaults()).unwrap();
    let extended = run(root, defaults().after(PASS_GRAPH, [ownership()])).unwrap();

    assert!(entity(&builtin, "package:ledger-client")["data"].get("internal").is_none());
    assert_eq!(
        entity(&extended, "package:ledger-client")["data"],
        json!({"version": "1.4.1", "source": SERVER, "internal": true, "owner": "payments"})
    );
    assert_eq!(entity(&extended, "package:acme-auth")["data"]["owner"], "identity");

    // Every other gem, every relationship and the metadata are the built-in's.
    for id in ["project-root", "package:jwt", "package:rack"] {
        assert_eq!(entity(&extended, id), entity(&builtin, id), "{id}");
    }
    assert_eq!(
        extended["entities"].as_array().unwrap().len(),
        builtin["entities"].as_array().unwrap().len()
    );
    assert_eq!(extended["relationships"], builtin["relationships"]);
    assert_eq!(extended["metadata"], builtin["metadata"]);
}

#[test]
fn a_revision_before_the_project_stays_absent() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("README.md"), "no gems yet\n").unwrap();
    let extended = run(directory.path(), defaults().after(PASS_GRAPH, [ownership()])).unwrap();
    assert_eq!(extended, run(directory.path(), defaults()).unwrap());
    assert_eq!(extended["presence"], "absent");
}

#[test]
fn a_composition_naming_a_missing_pass_fails() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("Gemfile.lock"), LOCKFILE).unwrap();
    let error = run(directory.path(), defaults().before("resolve", [ownership()])).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("`resolve`"), "{message}");
    assert!(message.contains("files, read, graph"), "{message}");
}
