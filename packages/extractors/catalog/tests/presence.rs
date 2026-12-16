//! Every built-in extractor reports its subject's `presence` on every path: absent
//! at a revision without what its inputs name, present for the repository-wide
//! ones, and in every golden extraction its own tests keep.

use projections_extractor_catalog::{IDS, collect};
use projections_extractor_sdk::testing::{Process, Runner};
use projections_extractor_sdk::{Output, normalize_extraction};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Inputs naming what an empty revision lacks, and the presence expected there.
fn cases() -> Vec<(&'static str, Value, &'static str)> {
    vec![
        ("workspace-dependencies", json!({}), "absent"),
        ("repository-map", json!({}), "present"),
        ("typescript-public-api", json!({"tsconfig": "tsconfig.json"}), "absent"),
        ("effect-di", json!({"tsconfig": "tsconfig.json"}), "absent"),
        ("rust-public-api", json!({"rustdocJson": "target/doc/api.json"}), "absent"),
        ("go-public-api", json!({"module": "services/ledger"}), "absent"),
        ("go-request-flows", json!({"module": "services/api"}), "absent"),
        ("swift-public-api", json!({"symbolGraphPath": "graphs"}), "absent"),
        ("python-public-api", json!({}), "absent"),
        ("php-public-api", json!({}), "absent"),
        ("cargo-dependencies", json!({}), "absent"),
        ("swift-package-dependencies", json!({}), "absent"),
        ("xcode-modules", json!({}), "absent"),
        ("nuget-dependencies", json!({}), "absent"),
        ("python-dependencies", json!({}), "absent"),
        ("bundler-dependencies", json!({}), "absent"),
        ("go-dependencies", json!({}), "absent"),
        ("mix-dependencies", json!({}), "absent"),
        ("composer-dependencies", json!({}), "absent"),
        ("terraform-infrastructure", json!({"planJsonPath": "plan.json"}), "absent"),
        ("terraform-modules", json!({}), "present"),
        ("azure-what-if", json!({"whatIfJsonPath": "what-if.json"}), "absent"),
        ("kubernetes-resources", json!({}), "absent"),
        ("aspire-app-model", json!({}), "absent"),
        ("github-actions-jobs", json!({"workflowPath": ".github/workflows/ci.yml"}), "absent"),
        ("github-agentic-workflows", json!({}), "absent"),
        ("tetragon-policies", json!({}), "absent"),
        ("dotnet-public-api", json!({"snapshot": "api.json"}), "absent"),
        ("dotnet-di", json!({"snapshot": "di.json"}), "absent"),
        ("nestjs-di", json!({"entry": "src/main.ts"}), "absent"),
        ("spring-di", json!({"project": "services/api"}), "absent"),
        ("openrewrite-data-tables", json!({"tables": "rewrite"}), "absent"),
        ("efcore-schema", json!({"snapshot": "model.json"}), "absent"),
        ("django-migrations", json!({}), "absent"),
        ("django-schema", json!({"settings": "shop.settings"}), "absent"),
        ("code-statistics", json!({}), "present"),
        ("prisma-schema", json!({}), "absent"),
        ("jpa-schema", json!({}), "absent"),
        ("rails-schema", json!({}), "absent"),
        ("rails-routes", json!({}), "absent"),
        ("ecto-schema", json!({}), "absent"),
        ("phoenix-routes", json!({}), "absent"),
        ("laravel-schema", json!({}), "absent"),
        ("laravel-routes", json!({}), "absent"),
        ("go-orm-schema", json!({}), "absent"),
        ("renderer-scenarios", json!({}), "present"),
        ("scip-file-references", json!({"index": "index.scip"}), "absent"),
        ("openapi-spec", json!({"document": "openapi.yaml"}), "absent"),
        (
            "command-output",
            json!({"commands": [{"id": "version", "label": "Version", "command": ["tool", "--version"]}]}),
            "present",
        ),
    ]
}

#[test]
fn every_built_in_reports_presence_at_a_revision_without_its_subject() {
    let cases = cases();
    let covered: Vec<&str> = cases.iter().map(|(id, _, _)| *id).collect();
    for id in IDS {
        assert!(covered.contains(id), "add a case for built-in {id}");
    }
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    // A revision with only an unrelated file; a tool that runs prints a line.
    fs::write(root.join("NOTES.txt"), "nothing to describe\n").unwrap();
    let runner: Arc<Runner> = Arc::new(|_, _| {
        Ok(Output {
            stdout: "1.0\n".into(),
            stderr: String::new(),
        })
    });
    let process = Process {
        trusted: true,
        checkout: root.clone(),
        runner: Some(runner),
    };
    for (id, inputs, expected) in cases {
        let cx = process.context(&root, json!({"id": "subject", "extractor": id, "inputs": inputs}));
        let extraction = collect(id, &cx)
            .and_then(|extraction| cx.finish(extraction))
            .unwrap_or_else(|error| panic!("{id}: {error:#}"));
        assert_eq!(extraction["presence"], expected, "{id}: {extraction}");
        normalize_extraction(&extraction).unwrap_or_else(|error| panic!("{id}: {error:#}"));
    }
}

fn goldens(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            goldens(&path, found);
        } else if name == "expected.json" || name.ends_with(".expected.json") {
            found.push(path);
        }
    }
}

#[test]
fn every_golden_extraction_of_a_built_in_reports_presence() {
    let extractors = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![];
    for id in IDS {
        let tests = extractors.join(id).join("tests");
        if tests.is_dir() {
            goldens(&tests, &mut files);
        }
    }
    let mut extractions = 0;
    for file in &files {
        let value: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        if value.get("protocolVersion").is_none() {
            continue;
        }
        extractions += 1;
        assert!(
            matches!(value["presence"].as_str(), Some("present" | "absent")),
            "{} doesn't report presence",
            file.display()
        );
    }
    assert!(extractions >= 30, "found only {extractions} golden extractions");
}

#[test]
fn an_empty_selection_is_an_error_rather_than_an_unreported_presence() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    fs::write(root.join("policy.yaml"), "kind: ConfigMap\n").unwrap();
    let process = Process {
        trusted: true,
        checkout: root.clone(),
        runner: None,
    };
    for (id, inputs) in [
        ("nuget-dependencies", json!({"assetsPaths": []})),
        ("nuget-dependencies", json!({"projects": []})),
        ("rails-routes", json!({"routes": []})),
        ("phoenix-routes", json!({"router": []})),
        ("ecto-schema", json!({"paths": []})),
        ("go-orm-schema", json!({"paths": []})),
        ("xcode-modules", json!({"projects": []})),
        ("tetragon-policies", json!({"paths": []})),
        ("github-agentic-workflows", json!({"paths": []})),
    ] {
        let cx = process.context(&root, json!({"id": "subject", "extractor": id, "inputs": inputs}));
        let error = collect(id, &cx).map_err(|error| format!("{error:#}")).unwrap_err();
        assert!(error.contains("at least one"), "{id} {inputs}: {error}");
    }
}
