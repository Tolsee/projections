//! scip-file-references' output, pinned: the extraction (or failure) it writes for each index and input, byte for
//! byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_scip_file_references::collect;
use projections_extractor_sdk::Output;
use projections_extractor_sdk::testing::{self, Process};
use protobuf::Message;
use scip::types::{Document, Index, Metadata, Occurrence, SymbolRole, ToolInfo};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn goldens() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens")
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

/// Pins what collecting `root` (whose files are `files`) with `inputs` on `host` writes: the extraction as
/// `<name>.json`, or the failure as `<name>.txt`.
fn pin(name: &str, host: &Process, root: &Path, files: &[&str], inputs: Value) {
    fs::create_dir_all(goldens()).unwrap();
    let definition = json!({"id": "impact", "extractor": "scip-file-references", "inputs": inputs});
    let cx = host
        .context(root, definition)
        .with_files(files.iter().map(|file| (*file).to_owned()).collect());
    match testing::extract(&cx, collect) {
        Ok(extraction) => golden(
            &goldens().join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens().join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
}

#[test]
fn the_fixture_index_is_pinned() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/scip-typescript")
        .canonicalize()
        .unwrap();
    let files = [
        "index.scip",
        "package.json",
        "src/app.ts",
        "src/lib.ts",
        "src/main.ts",
        "tsconfig.json",
    ];
    let host = Process::new(&root);
    pin("scip-typescript", &host, &root, &files, json!({"index": "index.scip"}));
    pin("index-missing", &host, &root, &files, json!({"index": "missing.scip"}));
}

const LIB: &str = "scip-typescript npm example 1.0.0 src/`lib.ts`/double().";

fn occurrence(line: i32, column: i32, symbol: &str, roles: i32) -> Occurrence {
    Occurrence {
        range: vec![line, column, column + 6],
        symbol: symbol.into(),
        symbol_roles: roles,
        ..Default::default()
    }
}

fn document(path: &str, occurrences: Vec<Occurrence>) -> Document {
    Document {
        relative_path: path.into(),
        occurrences,
        ..Default::default()
    }
}

/// An index of `documents`, by scip-typescript.
fn index(documents: Vec<Document>) -> Vec<u8> {
    Index {
        metadata: Some(Metadata {
            tool_info: Some(ToolInfo {
                name: "scip-typescript".into(),
                version: "0.3.0".into(),
                ..Default::default()
            })
            .into(),
            ..Default::default()
        })
        .into(),
        documents,
        ..Default::default()
    }
    .write_to_bytes()
    .unwrap()
}

/// Three files referring to each other's definitions, with locals, external symbols, forward definitions, and a
/// generated file the revision doesn't have.
fn documents() -> Vec<Document> {
    let definition = SymbolRole::Definition as i32;
    let other = "scip-typescript npm example 1.0.0 src/`util.ts`/clamp().";
    let mut app: Vec<Occurrence> = (0..60)
        .map(|n| {
            occurrence(
                10 + n,
                0,
                &format!("scip-typescript npm example 1.0.0 src/`util.ts`/helper{n}()."),
                0,
            )
        })
        .collect();
    app.extend([
        occurrence(0, 9, LIB, SymbolRole::Import as i32),
        occurrence(3, 4, LIB, SymbolRole::ReadAccess as i32),
        occurrence(3, 4, LIB, 0),
        occurrence(4, 4, "local 1", 0),
        occurrence(5, 0, "scip-typescript npm react 18.0.0 `index.d.ts`/useState().", 0),
        occurrence(6, 0, other, SymbolRole::ForwardDefinition as i32),
    ]);
    let mut util: Vec<Occurrence> = (0..60)
        .map(|n| {
            occurrence(
                n,
                0,
                &format!("scip-typescript npm example 1.0.0 src/`util.ts`/helper{n}()."),
                definition,
            )
        })
        .collect();
    util.extend([occurrence(70, 0, other, definition), occurrence(71, 0, LIB, 0)]);
    vec![
        document("src/app.ts", app),
        document(
            "src/lib.ts",
            vec![
                occurrence(0, 16, LIB, definition),
                occurrence(2, 2, LIB, 0),
                occurrence(3, 0, other, 0),
            ],
        ),
        document("src/util.ts", util),
        document("./src/util.ts", vec![occurrence(80, 0, LIB, 0)]),
        document("generated/out.ts", vec![occurrence(0, 0, LIB, 0)]),
    ]
}

const FILES: [&str; 3] = ["src/app.ts", "src/lib.ts", "src/util.ts"];

fn repository() -> tempfile::TempDir {
    let scratch = tempfile::tempdir().unwrap();
    for file in FILES {
        fs::create_dir_all(scratch.path().join(file).parent().unwrap()).unwrap();
        fs::write(scratch.path().join(file), "export {}\n").unwrap();
    }
    scratch
}

/// A trusted host whose indexer writes `index` to `--output`, or to `index.scip` in its directory.
fn indexer(root: &Path, index: Vec<u8>) -> Process {
    let mut host = Process::new(root);
    host.trusted = true;
    host.runner = Some(Arc::new(move |argv: &[String], cwd: &Path| {
        let output = match argv.iter().position(|a| a == "--output") {
            Some(i) => PathBuf::from(&argv[i + 1]),
            None => cwd.join("index.scip"),
        };
        fs::write(output, &index)?;
        Ok(Output {
            stdout: String::new(),
            stderr: String::new(),
        })
    }));
    host
}

#[test]
fn indexes_are_pinned() {
    let scratch = repository();
    let root = scratch.path().canonicalize().unwrap();
    let host = indexer(&root, index(documents()));
    let output = json!({"indexer": ["scip-typescript", "index", "--output", "{output}"]});
    pin("indexer", &host, &root, &FILES, output.clone());
    pin(
        "indexer-default-output",
        &host,
        &root,
        &FILES,
        json!({"indexer": ["scip-typescript", "index"]}),
    );
    pin(
        "indexer-root-missing",
        &host,
        &root,
        &FILES,
        json!({"indexer": ["scip-typescript"], "root": "packages/web"}),
    );
    let mut untrusted = indexer(&root, index(documents()));
    untrusted.trusted = false;
    pin("indexer-untrusted", &untrusted, &root, &FILES, output);
    pin("indexer-empty", &host, &root, &FILES, json!({"indexer": []}));
    pin("inputs-neither", &host, &root, &FILES, json!({}));
    pin(
        "inputs-both",
        &host,
        &root,
        &FILES,
        json!({"indexer": ["scip-go"], "index": "index.scip"}),
    );

    let mut files = FILES.to_vec();
    files.push("index.scip");
    let committed = Process::new(&root);
    fs::write(root.join("index.scip"), index(documents())).unwrap();
    pin("index-stale", &committed, &root, &files, json!({"index": "index.scip"}));
    pin(
        "indexer-would-overwrite",
        &host,
        &root,
        &files,
        json!({"indexer": ["scip-typescript", "index"]}),
    );
    let mut current = documents();
    current.pop();
    fs::write(root.join("index.scip"), index(current.clone())).unwrap();
    pin("index", &committed, &root, &files, json!({"index": "index.scip"}));
    let mut traversal = current.clone();
    traversal[0].relative_path = "../outside.ts".into();
    fs::write(root.join("index.scip"), index(traversal)).unwrap();
    pin("index-traversal", &committed, &root, &files, json!({"index": "index.scip"}));
    let mut empty = current.clone();
    empty[0].relative_path = String::new();
    fs::write(root.join("index.scip"), index(empty)).unwrap();
    pin("index-empty-path", &committed, &root, &files, json!({"index": "index.scip"}));
    let mut range = current;
    range[1].occurrences[1].range = vec![2, -1, 4];
    fs::write(root.join("index.scip"), index(range)).unwrap();
    pin("index-range", &committed, &root, &files, json!({"index": "index.scip"}));
    fs::write(root.join("index.scip"), b"\xff\xff\xff").unwrap();
    pin("index-invalid", &committed, &root, &files, json!({"index": "index.scip"}));
}
