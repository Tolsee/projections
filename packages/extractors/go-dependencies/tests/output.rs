//! go-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_go_dependencies::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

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
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let files = repository_files(&root).unwrap();
    let definition = json!({"id": "go", "extractor": "go-dependencies", "inputs": inputs});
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

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, text).unwrap();
}

/// A go.mod from before Go 1.17, with what the graph reads in every form: a module listed twice (once indirect), a
/// replacement for every version and one for a version, a directory replacement, exclusions and tools.
const LEGACY: &str = "module example.com/legacy\n\ngo 1.16\n\nrequire (\n\tgithub.com/pkg/errors v0.9.1\n\tgolang.org/x/text v0.3.7 // indirect\n\tgolang.org/x/text v0.3.7\n\texample.com/local v0.0.0-00010101000000-000000000000\n\texample.com/pinned v1.2.0 // indirect; for tests\n)\n\nreplace example.com/local => ../local\nreplace example.com/pinned v1.2.0 => example.com/fork v1.2.1\nreplace example.com/pinned => example.com/other v9.9.9\nreplace github.com/pkg/errors v0.8.0 => ../errors\n\nexclude golang.org/x/text v0.3.6\nexclude github.com/pkg/errors v0.9.0\ntool golang.org/x/tools/cmd/stringer\ntool example.com/gen\n";

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    // The committed go.mod files are `*.fixture`, so GitHub's dependency graph doesn't read their old pins.
    let fixtures = tempfile::tempdir().unwrap();
    for revision in ["v1", "v2"] {
        let committed = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/go-cli").join(revision);
        let text = fs::read_to_string(committed.join("go.mod.fixture")).unwrap();
        write(fixtures.path(), &format!("go-cli/{revision}/go.mod"), &text);
    }
    for revision in ["v1", "v2"] {
        check(
            &format!("go-cli-{revision}"),
            fixtures.path(),
            json!({"module": format!("go-cli/{revision}")}),
        );
    }
    check("go-cli-v2-dotted", fixtures.path(), json!({"module": "./go-cli/v2/"}));
    check("module-missing", fixtures.path(), json!({"module": "go-cli/v3"}));
    check("root-without-go-mod", fixtures.path(), json!({}));
    check("module-outside", fixtures.path(), json!({"module": "../elsewhere"}));
    check("module-not-text", fixtures.path(), json!({"module": 7}));

    let legacy = tempfile::tempdir().unwrap();
    write(legacy.path(), "go.mod", LEGACY);
    check("legacy", legacy.path(), json!({}));
    check("legacy-dot", legacy.path(), json!({"module": "."}));

    let bare = tempfile::tempdir().unwrap();
    write(bare.path(), "go.mod", "go 1.22\n");
    check("bare", bare.path(), json!({}));

    let malformed = tempfile::tempdir().unwrap();
    write(
        malformed.path(),
        "go.mod",
        "module example.com/broken\n\nrequire (\n\texample.com/a v1.0.0\n",
    );
    check("block-never-closed", malformed.path(), json!({}));
    write(
        malformed.path(),
        "go.mod",
        "module example.com/broken\nreplace example.com/a v1.0.0\n",
    );
    check("replace-without-arrow", malformed.path(), json!({}));
    write(malformed.path(), "go.mod", "module example.com/broken\nrequire example.com/a\n");
    check("require-malformed", malformed.path(), json!({}));
}
