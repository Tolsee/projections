//! workspace-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture
//! and input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_sdk::{repository_files, testing};
use projections_extractor_workspace_dependencies::collect;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A fresh directory under the workspace's target directory, canonical.
fn scratch(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/workspace-dependencies-output")
        .join(format!("{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A copy of fixture `name`'s files under `root/under`, without its golden extraction.
fn copy(name: &str, root: &Path, under: &str) {
    let from = fixtures().join(name);
    for file in repository_files(&from).unwrap() {
        let to = root.join(under).join(&file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(from.join(&file), to).unwrap();
    }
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

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`),
/// and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let files: Vec<String> = repository_files(&root)
        .unwrap()
        .into_iter()
        .filter(|file| !file.ends_with(".expected.json"))
        .collect();
    let definition = json!({"id": "dependencies", "extractor": "workspace-dependencies", "inputs": inputs});
    let cx = testing::context(&root, definition).with_files(files);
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

const FIXTURES: [&str; 10] = [
    "bun",
    "bun-v1",
    "bun-v3",
    "bun-workspace-alias",
    "npm",
    "pnpm",
    "pnpm-catalog",
    "pnpm-workspace-alias",
    "yarn-berry",
    "yarn-classic",
];

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    for name in FIXTURES {
        let root = fixtures().join(name);
        check(name, &root, json!({}));
        for manager in ["npm", "pnpm", "yarn", "bun"] {
            check(&format!("{name}-as-{manager}"), &root, json!({"packageManager": manager}));
        }
    }
    check("invalid-manager", &fixtures().join("npm"), json!({"packageManager": "deno"}));
    check("invalid-root", &fixtures().join("npm"), json!({"root": "../outside"}));

    let nested = scratch("nested");
    copy("pnpm", &nested, "web");
    write(&nested, "package.json", r#"{"name": "outer", "private": true}"#);
    check("nested-root", &nested, json!({"root": "web"}));
    check("nested-outer", &nested, json!({}));
    check("absent", &nested, json!({"root": "mobile"}));
    fs::remove_dir_all(&nested).unwrap();

    let cases: [(&str, &[(&str, &str)]); 7] = [
        (
            "no-lockfile",
            &[
                (
                    "package.json",
                    r#"{"name": "app", "workspaces": ["packages/*"], "dependencies": {"left-pad": "^1.3.0"}}"#,
                ),
                (
                    "packages/a/package.json",
                    r#"{"name": "a", "version": "1.0.0", "dependencies": {"app": "*"}}"#,
                ),
            ],
        ),
        (
            "ambiguous",
            &[
                ("package.json", r#"{"name": "app"}"#),
                ("package-lock.json", r#"{"lockfileVersion": 3, "packages": {"": {"name": "app"}}}"#),
                ("yarn.lock", "# yarn lockfile v1\n"),
            ],
        ),
        (
            "bun-binary",
            &[
                ("package.json", r#"{"name": "app", "dependencies": {"left-pad": "^1.3.0"}}"#),
                ("bun.lockb", "binary"),
            ],
        ),
        (
            "bun-too-new",
            &[
                ("package.json", r#"{"name": "app"}"#),
                ("bun.lock", r#"{"lockfileVersion": 99, "workspaces": {"": {"name": "app"}}}"#),
            ],
        ),
        (
            "unnamed",
            &[
                ("package.json", r#"{"name": "app", "workspaces": ["packages/*"]}"#),
                ("packages/a/package.json", r#"{"version": "1.0.0"}"#),
                ("packages/b/package.json", r#"{"name": "b", "dependencies": {"a": "*"}}"#),
            ],
        ),
        (
            "yarn-negated",
            &[
                (
                    "package.json",
                    r#"{"name": "app", "workspaces": ["packages/*", "!packages/legacy"]}"#,
                ),
                ("yarn.lock", "# yarn lockfile v1\n"),
                ("packages/a/package.json", r#"{"name": "a"}"#),
                ("packages/legacy/package.json", r#"{"name": "legacy"}"#),
            ],
        ),
        (
            "character-class",
            &[
                ("package.json", r#"{"name": "app", "workspaces": ["packages/[ab]"]}"#),
                ("packages/a/package.json", r#"{"name": "a"}"#),
            ],
        ),
    ];
    for (name, files) in cases {
        let root = scratch(name);
        for (path, text) in files {
            write(&root, path, text);
        }
        check(name, &root, json!({}));
        fs::remove_dir_all(&root).unwrap();
    }
}
