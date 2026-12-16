//! The extractor's runs of Cargo, against fixture rustdoc JSON.

use super::*;

/// The built-in's composition.
fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
use projections_extractor_sdk::{Output, testing};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type Run = (Vec<String>, BTreeMap<String, String>);

/// A trusted context whose `cargo rustdoc` writes the fixture's JSON, or, on a
/// stable toolchain, refuses `-Z`, and whose `cargo metadata` names `root` as
/// the workspace root. Runs are recorded in `runs`.
fn context(root: &Path, definition: Value, stable: bool, runs: Arc<Mutex<Vec<Run>>>) -> Context {
    let workspace = root.to_path_buf();
    testing::trusted(root, definition).with_tools(move |call| {
        let (argv, environment) = (call.argv, call.environment);
        runs.lock().unwrap().push((argv.to_vec(), environment.clone()));
        if stable {
            bail!("error: the option `Z` is only accepted on the nightly compiler");
        }
        if argv[1] == "metadata" {
            return Ok(Output {
                stdout: json!({"workspace_root": workspace}).to_string(),
                stderr: String::new(),
            });
        }
        let target = &argv[argv.iter().position(|arg| arg == "--target-dir").unwrap() + 1];
        fs::create_dir_all(Path::new(target).join("doc"))?;
        fs::write(
            Path::new(target).join("doc/fixture.json"),
            include_str!("../../rust-public-api/tests/fixtures/minimal.json"),
        )?;
        Ok(Output {
            stdout: String::new(),
            stderr: String::new(),
        })
    })
}

fn scratch_root() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/rust-public-api-unit-tests")
        .join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"fixture\"\n").unwrap();
    root.canonicalize().unwrap()
}

#[test]
fn runs_cargo_rustdoc_with_the_selected_toolchain_and_reads_its_json() {
    let root = scratch_root();
    let runs = Arc::default();
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"toolchain": "nightly-2026-09-17", "features": ["serde"], "noDefaultFeatures": true,
        "rustflags": ["--cfg", "acme_unstable"], "rustdocflags": ["--cfg", "docsrs", "--cfg", "acme_unstable"]}});
    let extraction = collect(&context(&root, definition, false, Arc::clone(&runs))).unwrap();
    assert_eq!(extraction["metadata"]["ecosystem"], "rust");
    let runs = runs.lock().unwrap();
    let (argv, environment) = &runs[0];
    assert_eq!(argv[..3], ["cargo", "rustdoc", "--lib"]);
    assert!(argv.windows(2).any(|pair| pair == ["--features", "serde"]));
    assert!(argv.contains(&"--no-default-features".to_owned()));
    assert_eq!(argv[argv.len() - 5..], ["--", "-Z", "unstable-options", "--output-format", "json"]);
    assert_eq!(environment["RUSTUP_TOOLCHAIN"], "nightly-2026-09-17");
    assert_eq!(environment["RUSTUP_AUTO_INSTALL"], "0");
    // Flags reach rustc and rustdoc as Cargo's encoded lists, for every crate documented.
    assert_eq!(environment["CARGO_ENCODED_RUSTFLAGS"], "--cfg\u{1f}acme_unstable");
    assert_eq!(
        environment["CARGO_ENCODED_RUSTDOCFLAGS"],
        "--cfg\u{1f}docsrs\u{1f}--cfg\u{1f}acme_unstable"
    );
    assert!(
        runs.iter()
            .all(|(_, environment)| environment["CARGO_ENCODED_RUSTFLAGS"] == "--cfg\u{1f}acme_unstable")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_workspace_members_evidence_is_relative_to_the_workspace_root() {
    let root = scratch_root();
    fs::create_dir_all(root.join("crates/fixture")).unwrap();
    fs::write(root.join("crates/fixture/Cargo.toml"), "[package]\nname = \"fixture\"\n").unwrap();
    let runs: Arc<Mutex<Vec<Run>>> = Arc::default();
    // Cargo runs rustdoc in the workspace root, so the span is `src/lib.rs` there, not under the member.
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"manifestPath": "crates/fixture/Cargo.toml"}});
    let extraction = collect(&context(&root, definition, false, Arc::clone(&runs))).unwrap();
    let hello = extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["id"] == "rust:fixture::hello")
        .unwrap();
    assert_eq!(hello["evidence"][0]["source"], "src/lib.rs");
    let runs = runs.lock().unwrap();
    assert_eq!(runs[1].0[1..4], ["metadata", "--no-deps", "--format-version"]);
    assert!(Path::new(runs[1].0.last().unwrap()).ends_with("crates/fixture/Cargo.toml"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_stable_toolchain_reports_the_nightly_requirement() {
    let root = scratch_root();
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {}});
    let error = format!("{:#}", collect(&context(&root, definition, true, Arc::default())).unwrap_err());
    assert!(error.contains("requires a nightly toolchain"), "{error}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_revision_without_the_package_has_no_api_and_runs_nothing() {
    let root = scratch_root();
    let runs: Arc<Mutex<Vec<Run>>> = Arc::default();
    // A crate a change adds: the workspace is there, the package isn't yet.
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"toolchain": "nightly", "package": "acme-new"}});
    let cx = context(&root, definition, false, Arc::clone(&runs));
    let extraction = cx.finish(collect(&cx).unwrap()).unwrap();
    assert_eq!(extraction["entities"], json!([]));
    assert_eq!(extraction["presence"], "absent");
    assert_eq!(extraction["missingInputs"], json!(["acme-new"]));
    projections_extractor_sdk::normalize_extraction(&extraction).unwrap();
    assert!(runs.lock().unwrap().is_empty());
    // Without the manifest, the whole crate is absent.
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"manifestPath": "missing/Cargo.toml"}});
    let cx = context(&root, definition, false, Arc::clone(&runs));
    let extraction = cx.finish(collect(&cx).unwrap()).unwrap();
    assert_eq!(
        (extraction["presence"].as_str(), extraction["missingInputs"].clone()),
        (Some("absent"), json!(["missing/Cargo.toml"]))
    );
    // The package is declared, in either quotes: cargo runs for it.
    fs::create_dir_all(root.join("crates/new")).unwrap();
    fs::write(root.join("crates/new/Cargo.toml"), "[package]\nname = 'acme-new' # added\n").unwrap();
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"toolchain": "nightly", "package": "acme-new"}});
    collect(&context(&root, definition, false, Arc::clone(&runs))).unwrap();
    assert!(runs.lock().unwrap()[0].0.windows(2).any(|pair| pair == ["--package", "acme-new"]));
    assert_eq!(package_name("[workspace]\n[dependencies]\nname = \"x\"\n"), None);
    fs::remove_dir_all(root).unwrap();
}

/// A trusted context for `tests/fixtures/glob-reexport`'s facade, whose
/// `cargo metadata` makes `facade-inner` a workspace member or not, and
/// whose `cargo rustdoc` for it fails when `documented` is false.
fn workspace(root: &Path, definition: Value, member: bool, documented: bool, runs: Arc<Mutex<Vec<Run>>>) -> Context {
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"facade\"\n").unwrap();
    let workspace = root.to_path_buf();
    testing::trusted(root, definition).with_tools(move |call| {
        let argv = call.argv.to_vec();
        runs.lock().unwrap().push((argv.clone(), call.environment.clone()));
        let output = |stdout: String| Output {
            stdout,
            stderr: String::new(),
        };
        if argv[1] == "metadata" {
            let (facade, inner) = ("path+file:///w/facade#0.1.0", "path+file:///w/inner#facade-inner@0.1.0");
            let members = if member { vec![facade, inner] } else { vec![facade] };
            return Ok(output(
                json!({
                    "packages": [
                        {"id": facade, "name": "facade", "version": "0.1.0", "targets": [{"name": "facade", "kind": ["lib"]}]},
                        {"id": inner, "name": "facade-inner", "version": "0.1.0", "targets": [{"name": "facade_inner", "kind": ["lib"]}]}
                    ],
                    "workspace_members": members,
                    "workspace_root": workspace,
                    "resolve": {"root": null, "nodes": [
                        {"id": facade, "deps": [{"name": "inner", "pkg": inner}], "features": ["serde"]},
                        {"id": inner, "deps": [], "features": ["color", "default"]}
                    ]}
                })
                .to_string(),
            ));
        }
        let package = argv
            .iter()
            .position(|arg| arg == "--package")
            .map_or("facade", |at| argv[at + 1].as_str());
        let (file, document) = match package {
            "facade" => ("facade.json", model::glob_fixture::facade()),
            _ if documented => ("facade_inner.json", model::glob_fixture::inner()),
            _ => bail!("error: could not document `facade-inner`"),
        };
        let target = Path::new(&argv[argv.iter().position(|arg| arg == "--target-dir").unwrap() + 1]).join("doc");
        fs::create_dir_all(&target)?;
        fs::write(target.join(file), document.to_string())?;
        Ok(output(String::new()))
    })
}

#[test]
fn glob_re_exports_of_another_crate_document_it_with_the_features_cargo_resolves() {
    let root = scratch_root();
    let runs: Arc<Mutex<Vec<Run>>> = Arc::default();
    let definition =
        json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"toolchain": "nightly", "package": "facade", "features": ["serde"]}});
    let extraction = collect(&workspace(&root, definition, true, true, Arc::clone(&runs))).unwrap();
    assert!(
        extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entity| entity["id"] == "rust:facade::builder::ArgGroup")
    );
    assert!(extraction["metadata"].get("limitations").is_none());
    let runs = runs.lock().unwrap();
    let argv: Vec<&[String]> = runs.iter().map(|(argv, _)| argv.as_slice()).collect();
    assert_eq!(argv.len(), 4);
    // After the crate's `cargo rustdoc`, its workspace root, then the dependency graph.
    assert!(argv[1].contains(&"--no-deps".to_owned()));
    // Without a package to select, `cargo metadata` takes the documented package's features by its name.
    assert!(argv[2].windows(2).any(|pair| pair == ["--features", "facade/serde"]));
    // A workspace member documented alone would have only its default features: it gets the resolved ones.
    assert!(argv[3].windows(2).any(|pair| pair == ["--package", "facade-inner@0.1.0"]));
    assert!(argv[3].windows(2).any(|pair| pair == ["--features", "color,default"]));
    assert!(argv[3].contains(&"--no-default-features".to_owned()));
    assert_eq!(runs[3].1["RUSTUP_TOOLCHAIN"], "nightly");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_crate_that_cannot_be_documented_leaves_its_glob_re_export_as_a_limitation() {
    let root = scratch_root();
    let runs: Arc<Mutex<Vec<Run>>> = Arc::default();
    // No `inputs.package`, as for a virtual manifest's default member: `cargo metadata` has no root to start from.
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"toolchain": "nightly"}});
    let extraction = collect(&workspace(&root, definition, false, false, Arc::clone(&runs))).unwrap();
    assert!(
        extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entity| entity["id"] == "rust:facade::*")
    );
    assert_eq!(
        extraction["metadata"]["limitations"],
        json!([
            "`pub use inner::*` in `facade` is not expanded: no rustdoc JSON for crate `facade_inner`",
            "crate `facade_inner` was not documented: `cargo rustdoc` failed for `facade-inner@0.1.0`"
        ])
    );
    // Cargo refuses features for a package outside the workspace, and unifies them itself.
    assert!(!runs.lock().unwrap()[3].0.iter().any(|arg| arg.contains("feature")));
    fs::remove_dir_all(root).unwrap();
}

/// A trusted context for a facade whose rustdoc JSON is `facade`, in a workspace with the member `facade-serve`,
/// whose rustdoc JSON is `serve`, and the registry crate `http`, which both depend on.
fn named_workspace(root: &Path, facade: Value, serve_document: Value, runs: Arc<Mutex<Vec<Run>>>) -> Context {
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"facade\"\n").unwrap();
    let workspace = root.to_path_buf();
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": {"toolchain": "nightly", "package": "facade"}});
    testing::trusted(root, definition).with_tools(move |call| {
        let argv = call.argv.to_vec();
        runs.lock().unwrap().push((argv.clone(), call.environment.clone()));
        let output = |stdout: String| Output { stdout, stderr: String::new() };
        let (facade_id, serve, http) = (
            "path+file:///w/facade#0.1.0",
            "path+file:///w/serve#facade-serve@0.1.0",
            "registry+https://github.com/rust-lang/crates.io-index#http@1.0.0",
        );
        let package = |id: &str, name: &str, version: &str| {
            json!({"id": id, "name": name, "version": version, "targets": [{"name": name.replace('-', "_"), "kind": ["lib"]}]})
        };
        if argv[1] == "metadata" {
            let mut packages = vec![package(facade_id, "facade", "0.1.0"), package(serve, "facade-serve", "0.1.0")];
            if !argv.contains(&"--no-deps".to_owned()) {
                packages.push(package(http, "http", "1.0.0"));
            }
            return Ok(output(
                json!({
                    "packages": packages,
                    "workspace_members": [facade_id, serve],
                    "workspace_root": workspace,
                    "resolve": {"root": null, "nodes": [
                        {"id": facade_id, "deps": [{"name": "serve", "pkg": serve}, {"name": "http", "pkg": http}], "features": []},
                        {"id": serve, "deps": [{"name": "http", "pkg": http}], "features": []},
                        {"id": http, "deps": [], "features": []}
                    ]}
                })
                .to_string(),
            ));
        }
        let package = argv.iter().position(|arg| arg == "--package").map_or("facade", |at| argv[at + 1].as_str());
        let (file, document) = match package {
            "facade" => ("facade.json", facade.clone()),
            "facade-serve@0.1.0" => ("facade_serve.json", serve_document.clone()),
            "http@1.0.0" => ("http.json", model::glob_fixture::http()),
            other => bail!("`{other}` is not in the workspace"),
        };
        let target = Path::new(&argv[argv.iter().position(|arg| arg == "--target-dir").unwrap() + 1]).join("doc");
        fs::create_dir_all(&target)?;
        fs::write(target.join(file), document.to_string())?;
        Ok(output(String::new()))
    })
}

#[test]
fn named_re_exports_document_workspace_crates_and_leave_registry_crates_opaque() {
    let root = scratch_root();
    let runs: Arc<Mutex<Vec<Run>>> = Arc::default();
    let extraction = collect(&named_workspace(
        &root,
        model::glob_fixture::named_facade(),
        model::glob_fixture::serve(),
        Arc::clone(&runs),
    ))
    .unwrap();
    let kind = |id: &str| {
        extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entity| entity["id"] == id)
            .map(|entity| entity["kind"].clone())
    };
    assert_eq!(kind("rust:facade::Limiter"), Some(json!("struct")));
    assert_eq!(kind("rust:facade::Status"), Some(json!("re-export")));
    assert!(extraction["metadata"].get("limitations").is_none());
    {
        let runs = runs.lock().unwrap();
        let packages: Vec<Option<&str>> = runs
            .iter()
            .map(|(argv, _)| argv.windows(2).find(|pair| pair[0] == "--package").map(|pair| pair[1].as_str()))
            .collect();
        assert_eq!(packages, [Some("facade"), None, None, Some("facade-serve@0.1.0")]);
        // A member documented alone gets the features the workspace resolves for it.
        assert!(runs[3].0.contains(&"--no-default-features".to_owned()));
    }

    // Re-exporting only a registry crate's items by name needs no dependency graph.
    let mut facade = model::glob_fixture::named_facade();
    facade["index"]["0"]["inner"]["module"]["items"] = json!([2]);
    facade["index"].as_object_mut().unwrap().remove("1");
    runs.lock().unwrap().clear();
    let extraction = collect(&named_workspace(&root, facade, model::glob_fixture::serve(), Arc::clone(&runs))).unwrap();
    assert!(
        extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entity| entity["id"] == "rust:facade::Status")
    );
    assert_eq!(runs.lock().unwrap().len(), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_named_re_export_of_a_registry_crate_a_glob_documents_expands() {
    // The facade's `pub use http::Status`, and the sibling's `pub use http::*`, which documents `http`.
    let root = scratch_root();
    let runs: Arc<Mutex<Vec<Run>>> = Arc::default();
    let cx = named_workspace(
        &root,
        model::glob_fixture::named_facade(),
        model::glob_fixture::serve_over_http(),
        Arc::clone(&runs),
    );
    let extraction = collect(&cx).unwrap();
    let status = extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["id"] == "rust:facade::Status")
        .unwrap();
    assert_eq!(status["kind"], "struct");
    assert_eq!(
        status["data"]["attributes"],
        json!([{"name": "reexportedFrom", "value": "http::Status"}])
    );
    // Documented once, for the glob.
    let documented = runs
        .lock()
        .unwrap()
        .iter()
        .filter(|(argv, _)| argv.contains(&"http@1.0.0".to_owned()))
        .count();
    assert_eq!(documented, 1);
    fs::remove_dir_all(root).unwrap();
}
