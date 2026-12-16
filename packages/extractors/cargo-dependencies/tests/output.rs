//! cargo-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_cargo_dependencies::collect;
use projections_extractor_sdk::{Context, Output, canonical, repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const CRATES: &str = "registry+https://github.com/rust-lang/crates.io-index";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap()
}

fn definition(inputs: Value) -> Value {
    json!({"id": "deps", "extractor": "cargo-dependencies", "renderer": "dependencies", "inputs": inputs})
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
/// diagnostics as `<name>.diagnostics.txt` when it has any, with the scratch directory `root` written `<root>`.
fn check(name: &str, cx: &Context, root: &Path) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    let scrub = |text: String| text.replace(&root.to_string_lossy().into_owned(), "<root>");
    match testing::extract(cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &scrub(format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap())),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &scrub(format!("{error:#}\n"))),
    }
    let diagnostics = scrub(cx.diagnostics());
    let file = goldens.join(format!("{name}.diagnostics.txt"));
    if !diagnostics.is_empty() || file.exists() {
        golden(&file, &diagnostics);
    }
}

/// A scratch directory, canonical as the context reads it.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = canonical(directory.path()).unwrap();
    (directory, root)
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A package of cargo metadata.
fn package(root: &Path, name: &str, version: &str, source: Option<&str>, directory: &str) -> Value {
    let manifest = format!("{}/{directory}/Cargo.toml", root.display());
    json!({"id": id(root, name, version, source, directory), "name": name, "version": version, "source": source, "manifest_path": manifest})
}

fn id(root: &Path, name: &str, version: &str, source: Option<&str>, directory: &str) -> String {
    match source {
        Some(source) => format!("{source}#{name}@{version}"),
        None => format!("path+file://{}/{directory}#{name}@{version}", root.display()),
    }
}

fn dependency(to: &str, name: &str, kinds: Value) -> Value {
    json!({"name": name, "pkg": to, "dep_kinds": kinds})
}

/// The cargo metadata of a workspace in `root` with members of the same name in two directories, a dependency on two
/// major lines of one crate, an aliased one, development and target-specific ones, and two Git revisions of one line.
fn metadata(root: &Path) -> Value {
    let git = |rev: &str| format!("git+https://example.com/acme/rope?rev={rev}#{rev}0000");
    let (rope1, rope2) = (git("aaaa"), git("bbbb"));
    let ids = [
        id(root, "app", "0.1.0", None, "."),
        id(root, "util", "0.1.0", None, "crates/a/util"),
        id(root, "util", "0.2.0", None, "crates/b/util"),
        id(root, "syn", "1.0.109", Some(CRATES), ""),
        id(root, "syn", "2.0.60", Some(CRATES), ""),
        id(root, "rope", "1.0.0", Some(&rope1), ""),
        id(root, "rope", "1.2.0", Some(&rope2), ""),
        id(root, "winapi", "0.3.9", Some(CRATES), ""),
    ];
    json!({
        "version": 1,
        "workspace_root": root,
        "workspace_members": [ids[0], ids[1], ids[2]],
        "packages": [
            package(root, "app", "0.1.0", None, "."),
            package(root, "util", "0.1.0", None, "crates/a/util"),
            package(root, "util", "0.2.0", None, "crates/b/util"),
            package(root, "syn", "1.0.109", Some(CRATES), ""),
            package(root, "syn", "2.0.60", Some(CRATES), ""),
            package(root, "rope", "1.0.0", Some(&rope1), ""),
            package(root, "rope", "1.2.0", Some(&rope2), ""),
            package(root, "winapi", "0.3.9", Some(CRATES), ""),
        ],
        "resolve": {"nodes": [
            {"id": ids[0], "deps": [
                dependency(&ids[1], "util", json!([{"kind": null, "target": null}])),
                dependency(&ids[2], "util2", json!([{"kind": "dev", "target": null}, {"kind": null, "target": null}])),
                dependency(&ids[4], "syn", json!([{"kind": "build", "target": null}])),
                dependency(&ids[7], "winapi", json!([{"kind": null, "target": "cfg(windows)"}])),
                dependency(&ids[5], "rope", json!([{"kind": null, "target": null}])),
            ]},
            {"id": ids[1], "deps": [dependency(&ids[3], "syn", json!([{"kind": null, "target": null}]))]},
            {"id": ids[2], "deps": [dependency(&ids[6], "rope", json!([{"kind": null, "target": null}]))]},
            {"id": ids[3], "deps": []},
            {"id": ids[4], "deps": []},
            {"id": ids[5], "deps": []},
            {"id": ids[6], "deps": []},
            {"id": ids[7], "deps": []},
        ], "root": null}
    })
}

/// An untrusted context importing `metadata` (as `metadata.json`) from `root`, with `edit` applied to it.
fn imported(root: &Path, edit: impl FnOnce(&mut Value)) -> Context {
    let mut document = metadata(root);
    edit(&mut document);
    write(root, "metadata.json", &serde_json::to_string(&document).unwrap());
    testing::context(root, definition(json!({"metadataPath": "metadata.json"}))).with_files(repository_files(root).unwrap())
}

/// A trusted context for a workspace in `root` holding `files`, whose stand-in Cargo of `version` prints the metadata
/// and, with `update`, updates the lockfile it is pointed at, as Cargo updates a stale one.
fn running(root: &Path, files: &[&str], version: &'static str, update: bool) -> Context {
    let workspace = root.to_path_buf();
    let document = metadata(root).to_string();
    testing::trusted(root, definition(json!({})))
        .with_files(files.iter().map(|file| (*file).to_owned()).collect())
        .with_tools(move |call| {
            let stdout = match call.argv[1].as_str() {
                "--version" => version.to_owned(),
                "locate-project" => json!({"root": workspace.join("Cargo.toml")}).to_string(),
                _ => {
                    if update {
                        let lockfile = call
                            .argv
                            .iter()
                            .find_map(|argument| argument.strip_prefix("resolver.lockfile-path="))
                            .map_or_else(
                                || workspace.join("Cargo.lock"),
                                |setting| serde_json::from_str::<String>(setting).unwrap().into(),
                            );
                        fs::write(lockfile, "# updated\n").unwrap();
                    }
                    document.clone()
                }
            };
            Ok(Output {
                stdout,
                stderr: String::new(),
            })
        })
}

#[test]
fn imports_metadata() {
    let root = fixtures();
    let cx =
        testing::context(&root, definition(json!({"metadataPath": "cargo-metadata.json"}))).with_files(repository_files(&root).unwrap());
    check("fixture", &cx, &root);
    let (_directory, root) = scratch();
    check("imported", &imported(&root, |_| {}), &root);
}

#[test]
fn a_revision_without_the_metadata_or_manifest_has_no_packages() {
    let (_directory, root) = scratch();
    let cx = testing::context(&root, definition(json!({"metadataPath": "metadata.json"}))).with_files(vec![]);
    check("absent-metadata", &cx, &root);
    let cx = testing::context(&root, definition(json!({"manifestPath": "crates/Cargo.toml"}))).with_files(vec![]);
    check("absent-manifest", &cx, &root);
}

#[test]
fn refuses_metadata_it_cant_read() {
    let (_directory, root) = scratch();
    check("version-2", &imported(&root, |document| document["version"] = json!(2)), &root);
    check("no-deps", &imported(&root, |document| document["resolve"] = Value::Null), &root);
    check(
        "unknown-package",
        &imported(&root, |document| {
            document["resolve"]["nodes"][0]["deps"][0]["pkg"] = json!("nowhere")
        }),
        &root,
    );
    check(
        "unknown-member",
        &imported(&root, |document| document["workspace_members"][0] = json!("nowhere")),
        &root,
    );
    check(
        "resolved-twice",
        &imported(&root, |document| {
            let rope = document["packages"][5].clone();
            document["packages"][6]["version"] = rope["version"].clone();
        }),
        &root,
    );
    check(
        "duplicate-id",
        &imported(&root, |document| {
            let first = document["packages"][3]["id"].clone();
            document["packages"][4]["id"] = first;
        }),
        &root,
    );
    check(
        "missing-name",
        &imported(&root, |document| document["packages"][0]["name"] = Value::Null),
        &root,
    );
}

#[test]
fn runs_cargo_against_the_revisions_lockfile() {
    let (_directory, root) = scratch();
    write(&root, "Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n");
    write(&root, "Cargo.lock", "# locked\n");
    let tracked = ["Cargo.lock", "Cargo.toml"];
    check(
        "locked",
        &running(&root, &tracked, "cargo 1.97.1 (c980f4866 2026-06-30)", false),
        &root,
    );
    check(
        "unlocked",
        &running(&root, &["Cargo.toml"], "cargo 1.97.1 (c980f4866 2026-06-30)", false),
        &root,
    );
    check(
        "stale",
        &running(&root, &tracked, "cargo 1.97.1 (c980f4866 2026-06-30)", true),
        &root,
    );
    check(
        "older-locked",
        &running(&root, &tracked, "cargo 1.96.0 (0 2026-05-01)", false),
        &root,
    );
    check("older-stale", &running(&root, &tracked, "cargo 1.96.0 (0 2026-05-01)", true), &root);
    check(
        "older-unlocked",
        &running(&root, &["Cargo.toml"], "cargo 1.96.0 (0 2026-05-01)", false),
        &root,
    );
    let untrusted = testing::context(&root, definition(json!({}))).with_files(tracked.map(str::to_owned).to_vec());
    check("untrusted", &untrusted, &root);
}
