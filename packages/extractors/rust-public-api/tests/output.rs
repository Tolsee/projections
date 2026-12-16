//! rust-public-api's output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.
//!
//! Cargo is simulated, so the extraction needs no nightly toolchain: `cargo rustdoc` writes the rustdoc JSON that
//! nightly-2026-09-17 wrote for the fixture's crates (`tests/fixtures/rustdoc`), and `cargo metadata` the workspace's
//! metadata, as Cargo writes it, with the workspace's directory for `{root}`.

use anyhow::bail;
use projections_extractor_rust_public_api::collect;
use projections_extractor_sdk::{Output, repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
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

/// How the simulated Cargo answers.
#[derive(Clone, Copy)]
enum Cargo {
    /// Documents each package with its generated JSON, by (package, file), and reads the workspace's metadata.
    Documents(&'static [(&'static str, &'static str)], Option<&'static str>),
    /// A stable toolchain, which refuses rustdoc's JSON output.
    Stable,
    /// A toolchain that isn't installed.
    Missing,
    /// `cargo rustdoc` writes two documents.
    Two,
}

fn simulated(root: &Path, definition: Value, cargo: Cargo) -> projections_extractor_sdk::Context {
    let workspace = root.to_path_buf();
    testing::trusted(root, definition)
        .with_files(repository_files(root).unwrap())
        .with_tools(move |call| {
            let argv = call.argv.to_vec();
            let output = |stdout: String| Output {
                stdout,
                stderr: String::new(),
            };
            match cargo {
                Cargo::Stable => bail!("error: the option `Z` is only accepted on the nightly compiler"),
                Cargo::Missing => bail!("error: toolchain 'nightly-2026-09-17-aarch64-apple-darwin' is not installed"),
                _ => {}
            }
            if argv[1] == "metadata" {
                let metadata = match cargo {
                    Cargo::Documents(_, Some(name)) => {
                        let text = fs::read_to_string(fixtures().join(format!("rustdoc/{name}.metadata.json"))).unwrap();
                        let root = workspace.to_string_lossy().replace('\\', "/");
                        let mut metadata: Value = serde_json::from_str(&text.replace("{root}", &root)).unwrap();
                        if argv.iter().any(|arg| arg == "--no-deps") {
                            metadata["resolve"] = Value::Null;
                        }
                        metadata
                    }
                    _ => json!({"workspace_root": workspace}),
                };
                return Ok(output(metadata.to_string()));
            }
            let target = Path::new(&argv[argv.iter().position(|arg| arg == "--target-dir").unwrap() + 1]).join("doc");
            fs::create_dir_all(&target)?;
            // A package spec, `facade-serve` or `facade-serve@0.1.0`.
            let package = argv
                .iter()
                .position(|arg| arg == "--package")
                .map(|at| argv[at + 1].split('@').next().unwrap_or_default());
            match cargo {
                Cargo::Documents(documents, _) => {
                    let found = documents.iter().find(|(name, _)| Some(*name) == package || package.is_none());
                    let Some((name, file)) = found else {
                        bail!("error: could not document `{}`", package.unwrap_or_default());
                    };
                    // rustdoc names the document after the crate.
                    let document = fs::read_to_string(fixtures().join(format!("rustdoc/{file}.json"))).unwrap();
                    fs::write(target.join(format!("{}.json", name.replace('-', "_"))), document)?;
                }
                _ => {
                    fs::write(target.join("one.json"), "{}")?;
                    fs::write(target.join("two.json"), "{}")?;
                }
            }
            Ok(output(String::new()))
        })
}

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`),
/// and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value, cargo: Cargo) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let definition = json!({"id": "api", "extractor": "rust-public-api", "inputs": inputs});
    let cx = simulated(&root, definition, cargo);
    match testing::extract(&cx, collect) {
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

const NIGHTLY: &str = "nightly-2026-09-17";
const GLOB: Cargo = Cargo::Documents(&[("facade", "glob-facade"), ("facade-inner", "glob-inner")], Some("glob"));
const GLOB_UNDOCUMENTED: Cargo = Cargo::Documents(&[("facade", "glob-facade")], Some("glob"));
const NAMED_BEFORE: Cargo = Cargo::Documents(&[("facade", "named-before-facade")], Some("named-before"));
const NAMED_AFTER: Cargo = Cargo::Documents(
    &[("facade", "named-after-facade"), ("facade-serve", "named-after-serve")],
    Some("named-after"),
);

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    let fixtures = fixtures();
    for (name, file) in [
        ("import-minimal", "minimal.json"),
        ("import-compatibility-before", "rustdoc/compatibility-before.json"),
        ("import-compatibility-after", "rustdoc/compatibility-after.json"),
        ("import-impl-targets", "rustdoc/impl-targets.json"),
        ("import-glob-facade", "rustdoc/glob-facade.json"),
        ("import-named-after-facade", "rustdoc/named-after-facade.json"),
    ] {
        check(name, &fixtures, json!({"rustdocJson": file}), Cargo::Two);
    }
    check(
        "import-absent",
        &fixtures,
        json!({"rustdocJson": "rustdoc/missing.json"}),
        Cargo::Two,
    );

    for side in ["before", "after"] {
        let documents: &'static [(&str, &str)] = match side {
            "before" => &[("throttle", "compatibility-before")],
            _ => &[("throttle", "compatibility-after")],
        };
        check(
            &format!("compatibility-{side}"),
            &fixtures.join(format!("compatibility/{side}")),
            json!({"toolchain": NIGHTLY}),
            Cargo::Documents(documents, None),
        );
    }
    check(
        "impl-targets",
        &fixtures.join("impl-targets"),
        json!({"toolchain": NIGHTLY, "features": [], "noDefaultFeatures": false, "rustflags": ["--cfg", "docsrs"]}),
        Cargo::Documents(&[("routes", "impl-targets")], None),
    );
    check(
        "glob",
        &fixtures.join("glob-reexport"),
        json!({"toolchain": NIGHTLY, "package": "facade"}),
        GLOB,
    );
    check(
        "glob-undocumented",
        &fixtures.join("glob-reexport"),
        json!({"toolchain": NIGHTLY, "package": "facade"}),
        GLOB_UNDOCUMENTED,
    );
    check(
        "named-before",
        &fixtures.join("named-reexport/before"),
        json!({"toolchain": NIGHTLY, "package": "facade"}),
        NAMED_BEFORE,
    );
    check(
        "named-after",
        &fixtures.join("named-reexport/after"),
        json!({"toolchain": NIGHTLY, "package": "facade"}),
        NAMED_AFTER,
    );

    let compatibility = fixtures.join("compatibility/before");
    check(
        "absent-manifest",
        &compatibility,
        json!({"manifestPath": "crates/missing/Cargo.toml"}),
        Cargo::Two,
    );
    check(
        "absent-package",
        &compatibility,
        json!({"toolchain": NIGHTLY, "package": "acme-new"}),
        Cargo::Two,
    );
    check("stable", &compatibility, json!({"toolchain": "stable"}), Cargo::Stable);
    check("missing-toolchain", &compatibility, json!({"toolchain": NIGHTLY}), Cargo::Missing);
    check("two-documents", &compatibility, json!({"toolchain": NIGHTLY}), Cargo::Two);
    check("invalid-toolchain", &compatibility, json!({"toolchain": "../nightly"}), Cargo::Two);
    check(
        "invalid-all-features",
        &compatibility,
        json!({"toolchain": NIGHTLY, "allFeatures": "yes"}),
        Cargo::Two,
    );
    check(
        "invalid-features",
        &compatibility,
        json!({"toolchain": NIGHTLY, "features": "serde"}),
        Cargo::Two,
    );
}
