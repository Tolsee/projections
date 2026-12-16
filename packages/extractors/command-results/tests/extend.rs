//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's conventions composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its passes are the
//! example the README's "Extending" section shows.

use projections_extractor_command_results::{PASS_RUN, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{Output, testing};
use serde_json::{Map, Value, json};

/// What the team's CLI prints for each command: its version, with the build's stamp, its plans and its help.
fn printed(argv: &[String]) -> &'static str {
    match argv.join(" ").as_str() {
        "shop --version" => "shop 2.4.0\nbuilt: 2026-12-15T10:42:07Z on ci-runner-17\n",
        "shop plans" => "basic   $5/month\npro    $15/month\n",
        _ => "Usage: shop <command>\n",
    }
}

/// The team's CLI stamps each build it prints the version of, which changes on every build and isn't the change a
/// reviewer looks for.
fn without_build_stamp() -> Pass {
    Pass::new("without-build-stamp", |results| {
        for captured in &mut results.captured {
            let kept: Vec<&str> = captured
                .text
                .split_inclusive('\n')
                .filter(|line| !line.starts_with("built: "))
                .collect();
            captured.text = kept.concat();
        }
        Ok(())
    })
}

/// Each output shows how many lines it has.
fn line_count() -> Pass {
    Pass::new("line-count", |results| {
        for captured in &mut results.captured {
            captured.data.insert("lines".into(), json!(captured.text.lines().count()));
        }
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_RUN, [without_build_stamp(), line_count()])
}

/// The extraction `passes` make of the team's commands, run by a stand-in for its CLI.
fn collect(passes: Passes) -> anyhow::Result<Value> {
    collect_with(passes, true)
}

/// The extraction `passes` make of the team's commands, by a stand-in for its CLI, or with the CLI missing.
fn collect_with(passes: Passes, installed: bool) -> anyhow::Result<Value> {
    let root = tempfile::tempdir().unwrap();
    let commands = json!([
        {"id": "version", "label": "shop --version", "command": ["shop", "--version"]},
        {"id": "plans", "label": "shop plans", "command": ["shop", "plans"], "presentation": "formatted"},
        {"id": "help", "label": "shop help", "command": ["shop", "help"], "presentation": "prose"},
    ]);
    let definition = json!({"id": "output", "extractor": "command-output", "inputs": {"commands": commands}});
    let cx = testing::trusted(root.path(), definition).with_tools(move |call| {
        anyhow::ensure!(installed, "shop isn't installed");
        Ok(Output {
            stdout: printed(call.argv).to_owned(),
            stderr: String::new(),
        })
    });
    testing::extract(&cx, |cx| extract(cx, passes))
}

fn by_id(extraction: &Value) -> Map<String, Value> {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| (entity["id"].as_str().unwrap().to_owned(), entity.clone()))
        .collect()
}

#[test]
fn a_teams_conventions_compose_on_the_built_in() {
    let built_in = collect(defaults()).unwrap();
    let extended = collect(compose()).unwrap();
    let (before, after) = (by_id(&built_in), by_id(&extended));

    // The version's output is without its build stamp, and each output shows its lines.
    assert_eq!(after["output:version"]["data"]["text"], "shop 2.4.0\n");
    let lines = |id: &str| after[id]["data"]["lines"].as_u64();
    assert_eq!(
        (lines("output:version"), lines("output:plans"), lines("output:help")),
        (Some(1), Some(2), Some(1))
    );

    // Everything else is the built-in's, as it draws it, but for the stamp and the line counts.
    assert_eq!(after.len(), before.len());
    for (id, entity) in &after {
        let mut drawn = entity.clone();
        let data = drawn["data"].as_object_mut().unwrap();
        data.remove("lines").unwrap();
        if id == "output:version" {
            data.insert("text".into(), before[id]["data"]["text"].clone());
        }
        assert_eq!(Some(&drawn), before.get(id), "{id}");
    }
    assert_ne!(before["output:version"]["data"]["text"], after["output:version"]["data"]["text"]);
    assert_eq!(extended["relationships"], built_in["relationships"]);
    assert_eq!(extended["metadata"], built_in["metadata"]);
    assert_eq!(extended["presence"], built_in["presence"]);
}

#[test]
fn a_composition_naming_a_missing_pass_fails_naming_its_passes() {
    // Before any pass runs: with the CLI missing, running the commands would fail first.
    for installed in [true, false] {
        let error = collect_with(defaults().after("stamps", [line_count()]), installed)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("a pass after `stamps`") && error.contains("commands, run, entities"),
            "{error}"
        );
    }
    // Without a missing pass, the missing CLI is the failure.
    let error = collect_with(defaults(), false).unwrap_err().to_string();
    assert!(!error.contains("a pass after"), "{error}");
}
