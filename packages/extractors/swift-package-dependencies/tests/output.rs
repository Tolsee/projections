//! swift-package-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each
//! fixture and input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_sdk::{Context, Output, canonical, repository_files, testing};
use projections_extractor_swift_package_dependencies::collect;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap()
}

fn definition(inputs: Value) -> Value {
    json!({"id": "swift", "extractor": "swift-package-dependencies", "inputs": inputs})
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Compares `actual` with the file at `path`, byte for byte, or writes it there with `PROJECTIONS_UPDATE_GOLDEN=1`.
fn golden(path: &Path, actual: &str) {
    if std::env::var("PROJECTIONS_UPDATE_GOLDEN").as_deref() == Ok("1") {
        fs::write(path, actual).unwrap();
        return;
    }
    let expected =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}; set PROJECTIONS_UPDATE_GOLDEN=1 to write it", path.display()));
    assert!(
        expected == actual,
        "{} differs from the output; set PROJECTIONS_UPDATE_GOLDEN=1 to accept:\n{actual}",
        path.display()
    );
}

/// Pins what collecting with `cx` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`), and its
/// diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, cx: &Context) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    match testing::extract(cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
    let diagnostics = cx.diagnostics();
    let file = goldens.join(format!("{name}.diagnostics.txt"));
    if !diagnostics.is_empty() || file.exists() {
        golden(&file, &diagnostics);
    }
}

/// An untrusted context reading the fixtures with `inputs`.
fn fixture(inputs: Value) -> Context {
    let root = fixtures();
    let files = repository_files(&root).unwrap();
    testing::context(&root, definition(inputs)).with_files(files)
}

/// A trusted context whose `swift package dump-package` prints the fixture's dump of the package it is run for.
fn dumping(inputs: Value) -> Context {
    let root = fixtures();
    let files = repository_files(&root).unwrap();
    testing::trusted(&root, definition(inputs)).with_files(files).with_tools(|call| {
        let dump = if call.argv[3].ends_with("Telemetry") {
            "harbor-packages-telemetry.dump.json"
        } else {
            "harbor.dump.json"
        };
        Ok(Output {
            stdout: fs::read_to_string(fixtures().join(dump))?,
            stderr: String::new(),
        })
    })
}

/// A scratch directory, canonical as the context reads it.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = canonical(directory.path()).unwrap();
    (directory, root)
}

#[test]
fn reads_the_fixtures_in_each_mode() {
    check("static", &fixture(json!({"root": "harbor"})));
    check(
        "imported",
        &fixture(json!({"root": "harbor", "manifestJsonPath": "harbor.dump.json"})),
    );
    check("dump-package", &dumping(json!({"root": "harbor", "manifest": "dump-package"})));
    check("absent", &fixture(json!({"root": "missing"})));
    check(
        "absent-imported",
        &fixture(json!({"root": "harbor", "manifestJsonPath": "missing.dump.json"})),
    );
    check("computed", &fixture(json!({"root": "computed"})));
    check(
        "computed-imported",
        &fixture(json!({"root": "computed", "manifestJsonPath": "computed.dump.json"})),
    );
}

#[test]
fn refuses_what_it_cant_read() {
    check(
        "untrusted-dump-package",
        &fixture(json!({"root": "harbor", "manifest": "dump-package"})),
    );
    check("unknown-manifest", &fixture(json!({"root": "harbor", "manifest": "evaluate"})));
    check(
        "dump-package-imported",
        &fixture(json!({"root": "harbor", "manifest": "dump-package", "manifestJsonPath": "harbor.dump.json"})),
    );
    check("outside", &fixture(json!({"root": "../elsewhere"})));
    check(
        "not-dump-package",
        &fixture(json!({"root": "harbor", "manifestJsonPath": "harbor/Package.resolved"})),
    );
}

#[test]
fn reads_what_it_cant_resolve_and_the_variants_it_leaves_out() {
    let (_directory, root) = scratch();
    write(
        &root,
        "Package.swift",
        "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(\n    name: \"Dock\",\n    products: [.library(name: \"Dock\", targets: [\"Dock\", \"Missing\"])],\n    dependencies: [.package(path: \"Local\"), .package(url: \"https://example.com/acme/rope.git\", from: \"1.0.0\")],\n    targets: [\n        .target(name: \"Dock\", dependencies: [\"Gone\", .product(name: \"Rope\", package: \"rope\"), .product(name: \"Absent\", package: \"Local\"), .target(name: \"Nowhere\")]),\n        .testTarget(name: \"DockTests\", dependencies: [\"Dock\"]),\n    ]\n)\n",
    );
    write(&root, "Package@swift-6.0.swift", "// swift-tools-version:6.0\n");
    write(
        &root,
        "Local/Package.swift",
        "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"Local\", products: [.library(name: \"Local\", targets: [\"Local\"])], targets: [.target(name: \"Local\")])\n",
    );
    write(&root, "Local/Package@swift-5.10.swift", "// swift-tools-version:5.10\n");
    let cx = testing::context(&root, definition(json!({}))).with_files(repository_files(&root).unwrap());
    check("unresolved", &cx);
}
