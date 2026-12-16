//! First-party components get no privileges. A built-in extractor is a process
//! speaking the public extractor protocol, so a definition that runs it as a
//! custom extractor command, `projections __extract <id>`, gets exactly the
//! extraction the built-in definition does.

use projections_cli::{extractors, runtime::Runner};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(unix)]
#[path = "../src/test_support.rs"]
mod test_support;

const EXECUTABLE: &str = env!("CARGO_BIN_EXE_projections");

fn extractors() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../extractors").canonicalize().unwrap()
}

fn copy(source: &Path, destination: &Path) {
    if source.is_dir() {
        fs::create_dir_all(destination).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &destination.join(entry.file_name()));
        }
    } else {
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::copy(source, destination).unwrap();
    }
}

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// Whether Python 3, which `python-public-api` parses with, is on PATH under one of the launchers it tries.
fn python_toolchain() -> bool {
    [&["python3"][..], &["python"], &["py", "-3"]].iter().any(|launcher| {
        Command::new(launcher[0])
            .args(&launcher[1..])
            .args(["-c", "import sys; sys.exit(sys.version_info < (3, 9))"])
            .output()
            .is_ok_and(|output| output.status.success())
    })
}

/// Whether the TypeScript extractors' toolchain is present: Node.js on PATH and
/// the built Node helper.
fn node_toolchain() -> bool {
    let helper = extractors().join("typescript-support/dist/extractor.mjs");
    helper.is_file()
        && Command::new("node")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
}

/// Each built-in extractor with inputs that need no toolchain beyond Node.js:
/// pre-exported snapshots, imported tool output, or a shell command.
fn cases(root: &Path) -> Vec<(&'static str, Value)> {
    let fixtures = |id: &str| extractors().join(id).join("tests/fixtures");
    copy(&fixtures("workspace-dependencies").join("npm"), &root.join("npm"));
    copy(&fixtures("cargo-dependencies"), &root.join("cargo"));
    copy(&fixtures("swift-package-dependencies").join("harbor"), &root.join("swift"));
    copy(&fixtures("xcode-modules").join("harbor-app"), &root.join("xcode"));
    copy(
        &fixtures("openrewrite-data-tables").join("junit5-migration/after/rewrite"),
        &root.join("openrewrite"),
    );
    copy(
        &fixtures("swift-public-api").join("compatibility/after.symbols"),
        &root.join("swift-api"),
    );
    copy(&fixtures("nuget-dependencies"), &root.join("nuget"));
    copy(&fixtures("python-dependencies").join("uv-workspace"), &root.join("python"));
    copy(
        &fixtures("bundler-dependencies").join("rails-app/v2/Gemfile.lock.fixture"),
        &root.join("bundler/Gemfile.lock"),
    );
    copy(
        &fixtures("go-dependencies").join("go-cli/v2/go.mod.fixture"),
        &root.join("go/go.mod"),
    );
    copy(&fixtures("mix-dependencies").join("phoenix-app/v2"), &root.join("mix"));
    for file in [
        "composer.json",
        "composer.lock",
        "packages/billing/composer.json",
        "packages/catalog/composer.json",
        "packages/search/composer.json",
        "packages/support/composer.json",
    ] {
        copy(
            &fixtures("composer-dependencies").join(format!("storefront/v2/{file}.fixture")),
            &root.join("composer").join(file),
        );
    }
    copy(&fixtures("php-public-api").join("ledgerkit/v2"), &root.join("php-api"));
    copy(
        &fixtures("terraform-infrastructure").join("aws/base.plan.json"),
        &root.join("terraform/plan.json"),
    );
    copy(
        &fixtures("terraform-modules").join("network/after"),
        &root.join("terraform-modules"),
    );
    copy(&fixtures("kubernetes-resources").join("shop/after"), &root.join("kubernetes"));
    copy(&fixtures("azure-what-if").join("base"), &root.join("azure"));
    copy(&fixtures("aspire-app-model").join("shop/after"), &root.join("aspire"));
    copy(&fixtures("rust-public-api").join("minimal.json"), &root.join("rust/rustdoc.json"));
    copy(
        &fixtures("github-actions-jobs").join("workflow.yml"),
        &root.join("workflows/ci.yml"),
    );
    copy(&fixtures("prisma-schema").join("schema.prisma"), &root.join("prisma/schema.prisma"));
    copy(&fixtures("jpa-schema").join("clinic/src/main"), &root.join("jpa"));
    copy(&fixtures("django-migrations").join("bookshop"), &root.join("django"));
    copy(&fixtures("rails-schema").join("storefront/db"), &root.join("rails/db"));
    copy(&fixtures("rails-routes").join("storefront/config"), &root.join("rails/config"));
    copy(&fixtures("ecto-schema").join("storefront/v2"), &root.join("phoenix"));
    copy(&fixtures("phoenix-routes").join("storefront/v2/lib"), &root.join("phoenix/lib"));
    copy(&fixtures("laravel-schema").join("helpdesk/v2"), &root.join("laravel"));
    copy(&fixtures("laravel-routes").join("helpdesk/v2"), &root.join("laravel"));
    copy(&fixtures("go-orm-schema").join("forge/v2"), &root.join("go-orm"));
    copy(&fixtures("openapi-spec").join("petstore/after"), &root.join("openapi"));
    copy(&fixtures("scip-file-references").join("scip-typescript"), &root.join("scip"));
    copy(&fixtures("tetragon-policies").join("library/repo/policies"), &root.join("tetragon"));
    copy(
        &fixtures("github-agentic-workflows").join("public/.github"),
        &root.join("agentic/.github"),
    );
    for (id, file) in [
        ("dotnet-public-api", "api.json"),
        ("dotnet-di", "di.json"),
        ("efcore-schema", "schema.json"),
        ("nestjs-di", "nestjs.json"),
        ("spring-di", "spring.json"),
        ("django-schema", "django.extraction.json"),
    ] {
        copy(&fixtures(id).join(file), &root.join("snapshots").join(id).join(file));
    }
    // Renderer scenarios, one compared: the built-in and the command both compare in the CLI's sandbox.
    let graph = |ids: &[&str]| {
        json!({"protocolVersion": 0, "schema": "graph/v0", "relationships": [],
            "entities": ids.iter().map(|id| json!({"id": id, "kind": "service", "label": id})).collect::<Vec<_>>()})
    };
    fs::create_dir_all(root.join("scenarios")).unwrap();
    fs::write(
        root.join("scenarios/scenarios.json"),
        serde_json::to_vec_pretty(
            &json!({"format": "projections.scenarios", "version": 0, "renderer": "graph", "scenarios": [
                {"id": "one", "title": "One revision", "extraction": graph(&["a"])},
                {"id": "split", "title": "A split", "before": graph(&["a"]), "after": graph(&["b", "c"])}
            ]}),
        )
        .unwrap(),
    )
    .unwrap();
    let snapshot = |id: &str, file: &str| json!({"snapshot": format!("snapshots/{id}/{file}")});
    let mut cases = vec![
        ("workspace-dependencies", json!({"root": "npm"})),
        ("repository-map", json!({})),
        ("code-statistics", json!({})),
        ("cargo-dependencies", json!({"metadataPath": "cargo/cargo-metadata.json"})),
        ("swift-package-dependencies", json!({"root": "swift"})),
        ("xcode-modules", json!({"projects": ["xcode/Harbor.xcodeproj"]})),
        ("openrewrite-data-tables", json!({"tables": "openrewrite"})),
        ("swift-public-api", json!({"symbolGraphPath": "swift-api", "modules": ["Ledger"]})),
        ("nuget-dependencies", json!({"assetsPaths": ["nuget/nuget/project.assets.json"]})),
        ("python-dependencies", json!({"root": "python"})),
        ("bundler-dependencies", json!({"lockfile": "bundler/Gemfile.lock"})),
        ("go-dependencies", json!({"module": "go"})),
        ("mix-dependencies", json!({"root": "mix"})),
        ("composer-dependencies", json!({"root": "composer"})),
        ("php-public-api", json!({"root": "php-api"})),
        ("terraform-infrastructure", json!({"planJsonPath": "terraform/plan.json"})),
        ("terraform-modules", json!({"include": ["terraform-modules/**/*.tf"]})),
        (
            "azure-what-if",
            json!({"whatIfJsonPath": "azure/what-if.json", "templateJsonPath": "azure/main.json"}),
        ),
        ("kubernetes-resources", json!({"paths": ["kubernetes/**/*.yaml"]})),
        ("aspire-app-model", json!({"include": ["aspire/**/*.cs"]})),
        ("rust-public-api", json!({"rustdocJson": "rust/rustdoc.json"})),
        ("github-actions-jobs", json!({"workflowPath": "workflows/ci.yml"})),
        ("github-agentic-workflows", json!({"paths": ["agentic/.github/workflows/*.md"]})),
        ("prisma-schema", json!({"schema": "prisma/schema.prisma"})),
        ("jpa-schema", json!({"sources": ["jpa"]})),
        ("django-migrations", json!({"apps": ["django/**"], "userModel": "accounts.User"})),
        ("rails-schema", json!({"schema": "rails/db/schema.rb"})),
        ("rails-routes", json!({"routes": "rails/config/routes.rb"})),
        (
            "ecto-schema",
            json!({"paths": ["phoenix/lib"], "migrations": "phoenix/priv/repo/migrations"}),
        ),
        ("phoenix-routes", json!({"router": "phoenix/lib/storefront_web/router.ex"})),
        ("laravel-schema", json!({"application": "laravel"})),
        ("laravel-routes", json!({"application": "laravel"})),
        ("go-orm-schema", json!({"paths": ["go-orm"]})),
        ("openapi-spec", json!({"document": "openapi/openapi.yaml"})),
        ("renderer-scenarios", json!({"include": ["scenarios/**/scenarios.json"]})),
        (
            "tetragon-policies",
            json!({"paths": ["tetragon/**/*.yaml"], "namespace": "security"}),
        ),
        ("scip-file-references", json!({"index": "scip/index.scip", "root": "scip"})),
        ("dotnet-public-api", snapshot("dotnet-public-api", "api.json")),
        ("dotnet-di", snapshot("dotnet-di", "di.json")),
        ("efcore-schema", snapshot("efcore-schema", "schema.json")),
        ("nestjs-di", snapshot("nestjs-di", "nestjs.json")),
        ("spring-di", snapshot("spring-di", "spring.json")),
        ("django-schema", snapshot("django-schema", "django.extraction.json")),
    ];
    #[cfg(unix)]
    {
        // A stand-in for go-public-api's Go program: the extractor protocol, without Go.
        let helper = root.join("tools/go-helper");
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        test_support::write_executable(
            &helper,
            "#!/bin/sh\nprintf '%s' '{\"protocolVersion\":0,\"schema\":\"api/v0\",\"entities\":[{\"id\":\"go:example.Reader\",\"kind\":\"interface\",\"label\":\"Reader\",\"data\":{\"signature\":\"type Reader interface{ Read() }\"}}],\"relationships\":[],\"metadata\":{\"ecosystem\":\"go\"}}'\n",
        );
        // The repository's Go module is the go-dependencies fixture's, below `go`.
        cases.push((
            "go-public-api",
            json!({"goHelperPath": helper, "module": "go", "patterns": ["./..."]}),
        ));
        // A stand-in for its flows mode: one route and the handler that serves it.
        let flows = root.join("tools/go-flows-helper");
        test_support::write_executable(
            &flows,
            "#!/bin/sh\nprintf '%s' '{\"protocolVersion\":0,\"schema\":\"architecture/v0\",\"entities\":[{\"id\":\"route:GET /health\",\"kind\":\"route\",\"label\":\"GET /health\",\"data\":{\"method\":\"GET\",\"path\":\"/health\"}},{\"id\":\"func:api.health\",\"kind\":\"handler\",\"label\":\"health\",\"data\":{\"function\":\"func:api.health\"}}],\"relationships\":[{\"id\":\"calls:route:GET /health->func:api.health\",\"kind\":\"calls\",\"from\":\"route:GET /health\",\"to\":\"func:api.health\"}],\"metadata\":{\"ecosystem\":\"go\"}}'\n",
        );
        cases.push((
            "go-request-flows",
            json!({"goHelperPath": flows, "module": "go", "patterns": ["./..."]}),
        ));
        cases.push((
            "command-output",
            json!({"commands": [{"id": "greeting", "label": "Greeting", "command": ["/bin/sh", "-c", "printf 'hello\\n'"]}]}),
        ));
    }
    if python_toolchain() {
        copy(&fixtures("python-public-api").join("tinyconf"), &root.join("python-api"));
        cases.push(("python-public-api", json!({"root": "python-api"})));
    } else {
        eprintln!("python-public-api is not compared: it needs Python 3.9 or newer on PATH");
    }
    if node_toolchain() {
        let opensource = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for file in [
            "packages/schemas/package.json",
            "packages/schemas/tsconfig.json",
            "packages/schemas/src",
            "tsconfig.base.json",
        ] {
            copy(&opensource.join(file), &root.join("api").join(file));
        }
        // The compiler and project dependencies, installed from this workspace's lockfile.
        for package in [
            "node_modules/typescript",
            "node_modules/typebox",
            "node_modules/effect",
            "node_modules/@standard-schema/spec",
            "node_modules/fast-check",
            "node_modules/pure-rand",
        ] {
            copy(&opensource.join(package), &root.join(package));
        }
        cases.push((
            "typescript-public-api",
            json!({"tsconfig": "api/packages/schemas/tsconfig.json", "entrypoints": {".": "api/packages/schemas/src/index.ts"}}),
        ));
        copy(&extractors().join("typescript-support/test/fixtures/effect"), &root.join("effects"));
        cases.push(("effect-di", json!({"tsconfig": "effects/tsconfig.json"})));
    } else {
        eprintln!("typescript-public-api and effect-di are not compared: they need Node.js and the built Node helper (npm run build)");
    }
    cases
}

#[test]
fn every_built_in_extractor_runs_identically_as_a_custom_extractor_command() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("repository");
    fs::create_dir_all(root.join(".projections")).unwrap();
    let cases = cases(&root);
    fs::write(root.join(".gitignore"), "node_modules\n").unwrap();
    for (id, inputs) in &cases {
        let builtin = json!({"id": id, "extractor": id, "renderer": "graph", "inputs": inputs,
            "execution": {"timeoutMs": 120000}});
        let mut command = builtin.clone();
        command["id"] = json!(format!("{id}-command"));
        command["extractor"] = json!({"command": [EXECUTABLE, "__extract", id]});
        for definition in [builtin, command] {
            fs::write(
                root.join(".projections")
                    .join(format!("{}.json", definition["id"].as_str().unwrap())),
                serde_json::to_vec_pretty(&definition).unwrap(),
            )
            .unwrap();
        }
    }
    git(&root, &["init", "-q"]);
    git(&root, &["add", "--all"]);
    git(
        &root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "fixture",
        ],
    );

    let covered: BTreeSet<&str> = cases.iter().map(|(id, _)| *id).collect();
    let expected: BTreeSet<&str> = extractors::IDS
        .iter()
        .copied()
        .filter(|id| cfg!(unix) || !["go-public-api", "go-request-flows", "command-output"].contains(id))
        .filter(|id| node_toolchain() || !["typescript-public-api", "effect-di"].contains(id))
        .filter(|id| python_toolchain() || *id != "python-public-api")
        .collect();
    assert_eq!(covered, expected, "every built-in extractor is compared");

    // A custom command is repository code, so it always needs trust; the built-in
    // runs with the same grant, so both receive the same request.
    let runner = Runner::new(root.clone(), true).with_executable(EXECUTABLE);
    let batch = runner.show_all("HEAD", &[]).unwrap();
    let extracted = |id: &str| {
        let result = batch["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|result| result["id"] == id)
            .unwrap_or_else(|| panic!("{id} was not extracted"));
        assert_eq!(result["status"], "extracted", "{id}: {result}");
        result["extraction"].clone()
    };
    for (id, _) in &cases {
        let builtin = extracted(id);
        let custom = extracted(&format!("{id}-command"));
        assert!(
            !builtin["extraction"]["entities"].as_array().unwrap().is_empty(),
            "{id} extracted nothing"
        );
        assert_eq!(
            serde_json::to_string(&builtin["extraction"]).unwrap(),
            serde_json::to_string(&custom["extraction"]).unwrap(),
            "{id}"
        );
        assert_eq!(builtin["digest"], custom["digest"], "{id}");
        assert_eq!(builtin["provenance"]["extractor"]["id"], *id);
    }
}
