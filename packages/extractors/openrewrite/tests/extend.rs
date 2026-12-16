//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's convention composed on top of the
//! built-in's default composition, through the public library alone, without changing the built-in. Its pass is the
//! example the README's "Extending" section shows.

use projections_extractor_openrewrite::{PASS_USES, Pass, Passes, comments, defaults, extract, parse, project_source, source_id};
use projections_extractor_sdk::{key, relationship, repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// The data table the team's own recipe exports: each source file's feature-flag checks.
const FLAG_CHECKS: &str = "com.example.table.FeatureFlagChecks";

/// The team's convention: its `FindFeatureFlags` recipe exports which feature flags each source file checks, a table
/// the built-in ignores. Each flag a drawn source checks is drawn, and the source checks it.
fn flags() -> Pass {
    Pass::new("feature-flags", |database| {
        for path in &database.beside {
            let text = database.cx.read_source(path)?;
            if !comments(&text).0.iter().any(|comment| comment == &format!("@name {FLAG_CHECKS}")) {
                continue;
            }
            let table = parse(&text)?;
            let column = |name: &str| table.header.iter().position(|header| header == name);
            let (Some(file), Some(flag)) = (column("sourceFile"), column("flag")) else {
                anyhow::bail!("{path} has no sourceFile and flag columns");
            };
            for row in &table.rows {
                let Some(source) = project_source(&database.options, &row[file]) else {
                    continue;
                };
                let source = source_id(&source);
                if !database.graph.entities.contains_key(&source) {
                    continue;
                }
                let id = key(&["flag", &row[flag]]);
                database
                    .graph
                    .entities
                    .entry(id.clone())
                    .or_insert_with(|| json!({"id": id, "kind": "feature-flag", "label": row[flag]}));
                database.graph.relate(relationship("checks", &source, &id));
            }
        }
        Ok(())
    })
}

/// The convention on top of the built-in.
fn compose() -> Passes {
    defaults().after(PASS_USES, [flags()])
}

const CACHE: &str = "larkspur-core/src/test/java/com/example/larkspur/forecast/ForecastCacheTest.java";

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to.join(entry.file_name())),
            false => {
                fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }
}

/// The extraction `passes` make of the fixture's head with `inputs`, with the team's table beside OpenRewrite's.
fn extraction(passes: Passes, inputs: &Value) -> Value {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../openrewrite-data-tables/tests/fixtures/junit5-migration/after");
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    copy(&fixture, &root);
    fs::write(
        root.join(format!("rewrite/{FLAG_CHECKS}.csv")),
        format!("# @name {FLAG_CHECKS}\nsourceFile,flag\n{CACHE},forecast-cache-v2\n{CACHE},forecast-cache-v2\nunknown/src/main/java/A.java,retired\n"),
    )
    .unwrap();
    let definition = json!({"id": "openrewrite", "extractor": "openrewrite-data-tables", "inputs": inputs});
    let cx = testing::context(&root, definition).with_files(repository_files(&root).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes)).unwrap()
}

#[test]
fn a_teams_own_data_table_composes_on_the_default() {
    // Declared tables, and the tables found without inputs.tables, as CI exports them.
    for (inputs, ignored) in [
        (json!({"tables": "rewrite"}), json!([format!("rewrite/{FLAG_CHECKS}.csv")])),
        (json!({}), json!([])),
    ] {
        let built_in = extraction(defaults(), &inputs);
        let extended = extraction(compose(), &inputs);

        // The built-in doesn't read the team's table.
        assert_eq!(built_in["metadata"]["ignoredFiles"], ignored, "{inputs}");
        let flags = |extraction: &Value| {
            extraction["entities"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|entity| entity["kind"] == "feature-flag")
                .map(|entity| entity["label"].clone())
                .collect::<Vec<_>>()
        };
        assert!(flags(&built_in).is_empty());

        // Only the flag a drawn source checks is drawn, once.
        assert_eq!(flags(&extended), [json!("forecast-cache-v2")], "{inputs}");
        let checks: Vec<(Value, Value)> = extended["relationships"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|edge| edge["kind"] == "checks")
            .map(|edge| (edge["from"].clone(), edge["to"].clone()))
            .collect();
        assert_eq!(checks, [(json!(source_id(CACHE)), json!("flag:forecast-cache-v2"))]);

        // Everything else is as the built-in draws it: the same entities, relationships and metadata.
        let mut restored = extended.clone();
        restored["entities"]
            .as_array_mut()
            .unwrap()
            .retain(|entity| entity["kind"] != "feature-flag");
        restored["relationships"]
            .as_array_mut()
            .unwrap()
            .retain(|edge| edge["kind"] != "checks");
        assert_eq!(restored, built_in);
    }
}

#[test]
fn a_nested_project_reads_the_teams_table_beside_a_table_outside_it() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    fs::create_dir_all(root.join("app/src/main/java/a")).unwrap();
    fs::write(root.join("app/src/main/java/a/App.java"), "").unwrap();
    fs::create_dir_all(root.join("tables")).unwrap();
    fs::write(
        root.join("tables/TypeUses.csv"),
        "sourceFile,concreteType\napp/src/main/java/a/App.java,java.time.Instant\n",
    )
    .unwrap();
    fs::write(
        root.join(format!("tables/{FLAG_CHECKS}.csv")),
        format!("# @name {FLAG_CHECKS}\nsourceFile,flag\napp/src/main/java/a/App.java,clock-skew\n"),
    )
    .unwrap();
    let definition = json!({"id": "openrewrite", "extractor": "openrewrite-data-tables", "inputs": {"tables": "../tables/TypeUses.csv"}});
    let mut request = testing::request(&root, definition, false);
    request["repository"]["project"] = json!("app");
    let cx = projections_extractor_sdk::Context::new("openrewrite-data-tables", request)
        .unwrap()
        .with_files(repository_files(&root).unwrap());
    let extraction = testing::extract(&cx, |cx| extract(cx, compose())).unwrap();
    let edge = extraction["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["kind"] == "checks")
        .unwrap();
    assert_eq!(
        (&edge["from"], &edge["to"]),
        (&json!(source_id("src/main/java/a/App.java")), &json!("flag:clock-skew"))
    );
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let scratch = tempfile::tempdir().unwrap();
    let definition = json!({"id": "openrewrite", "extractor": "openrewrite-data-tables", "inputs": {"tables": "rewrite"}});
    let cx = testing::context(scratch.path(), definition).with_files(vec![]);
    let error = extract(&cx, defaults().after("graph", [flags()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `graph`") && error.contains("tables, uses, dependencies"),
        "{error}"
    );
}
