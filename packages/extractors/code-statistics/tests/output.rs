//! code-statistics' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_code_statistics::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// The largest file it reads, as the extractor bounds it: 8 MiB.
const LIMIT: usize = 8 * 1024 * 1024;
/// How many of its first bytes it reads for a NUL, which makes a file binary.
const SNIFFED: usize = 8000;
/// More files of one language than the evidence it lists (25).
const MANY: usize = 30;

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
    let definition = json!({"id": "statistics", "extractor": "code-statistics", "inputs": inputs});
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

fn write(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, bytes).unwrap();
}

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name).join("repo")
}

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    let polyglot = fixture("polyglot");
    check("polyglot", &polyglot, json!({}));
    check("polyglot-without-default-excludes", &polyglot, json!({"defaultExcludes": false}));
    check("polyglot-default-excludes-on", &polyglot, json!({"defaultExcludes": true}));
    check(
        "polyglot-include",
        &polyglot,
        json!({"include": ["src/**", "tests/**", "vendor/**"]}),
    );
    check("polyglot-exclude", &polyglot, json!({"exclude": ["**/*.md", "web/**"]}));
    check(
        "polyglot-include-and-exclude",
        &polyglot,
        json!({"include": ["web/**"], "exclude": ["**/*.test.*"]}),
    );
    check("polyglot-no-tests", &polyglot, json!({"tests": []}));
    check("polyglot-custom-tests", &polyglot, json!({"tests": ["app/**", "**/*.sh"]}));
    check(
        "polyglot-empty-inputs",
        &polyglot,
        json!({"include": [], "exclude": [], "languages": {}}),
    );

    let options = fixture("options");
    let inputs: Value = serde_json::from_str(&fs::read_to_string(options.parent().unwrap().join("inputs.json")).unwrap()).unwrap();
    check("options", &options, inputs);
    check("options-defaults", &options, json!({}));
}

#[test]
fn every_invalid_input_writes_its_golden_failure() {
    let root = fixture("options");
    check("include-not-array", &root, json!({"include": "src/**"}));
    check("include-null", &root, json!({"include": null}));
    check("include-empty-pattern", &root, json!({"include": [""]}));
    check("include-not-text", &root, json!({"include": [7]}));
    check("exclude-not-array", &root, json!({"exclude": {"vendor": true}}));
    check("default-excludes-not-boolean", &root, json!({"defaultExcludes": "no"}));
    check("default-excludes-null", &root, json!({"defaultExcludes": null}));
    check("languages-not-object", &root, json!({"languages": [".inc"]}));
    check("languages-value-not-text", &root, json!({"languages": {".inc": 7}}));
    check("languages-value-empty", &root, json!({"languages": {".inc": " "}}));
    check("languages-key-without-dot", &root, json!({"languages": {"inc": "PHP"}}));
    check("languages-key-only-dot", &root, json!({"languages": {".": "PHP"}}));
    check("languages-unknown", &root, json!({"languages": {".inc": "Made Up"}}));
    // A key of tokei's (`Cpp`) is a name, and so is its display name in any case (`c++`), but not its key lowercased.
    check("languages-lowercase-key", &root, json!({"languages": {".inc": "cpp"}}));
    check("tests-not-array", &root, json!({"tests": "**/test/**"}));
    check("tests-entry-not-text", &root, json!({"tests": [null]}));
    // Inputs are read in one order: languages, defaultExcludes, exclude, include, tests.
    check(
        "first-invalid-input-fails",
        &root,
        json!({"tests": 1, "include": 1, "exclude": 1, "defaultExcludes": 1, "languages": 1}),
    );
}

#[test]
fn languages_overrides_in_every_form_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "a.inc", "<?php\n// one\necho 1;\n");
    write(root, "B.INC", "<?php\necho 2;\n");
    write(root, "c.h", "int c();\n");
    write(root, "d.hh", "// d\nint d();\n");
    write(root, "e.foo", "fn e() {}\n");
    write(root, "f.d.ts", "# f\nx = 1\n");
    write(root, "g.ts", "const g = 1;\n");
    write(root, "Makefile", "all:\n\techo\n");
    let inputs = json!({"languages": {".INC": "php", ".h": "Cpp", ".hh": "c++", ".foo": "Rust", ".d.ts": "Python"}});
    check("languages-every-form", root, inputs);
    check("languages-none", root, json!({}));
}

#[test]
fn each_skip_and_limit_writes_its_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "nul.rs", b"fn a() {}\n\0\n");
    let mut late = b"// padding\n".repeat(SNIFFED / 11 + 1);
    late.truncate(SNIFFED);
    late.extend_from_slice(b"\0\nfn b() {}\n");
    write(root, "late-nul.rs", &late);
    write(root, "limit.rs", b"x\n".repeat(LIMIT / 2));
    write(root, "huge.rs", [b"x\n".repeat(LIMIT / 2), b"x".to_vec()].concat());
    write(root, "empty.py", "");
    write(root, "notes.unknownext", "notes\n");
    write(root, "script", "#!/usr/bin/env python3\nprint(1)\n");
    write(root, "Dockerfile", "FROM scratch\n");
    write(root, "src/real.rs", "fn real() {}\n");
    check("skips", root, json!({}));
}

#[cfg(unix)]
#[test]
fn symlinks_are_unreadable_in_the_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "real.rs", "fn real() {}\n");
    std::os::unix::fs::symlink("real.rs", root.join("link.rs")).unwrap();
    std::os::unix::fs::symlink("missing.rs", root.join("dangling.rs")).unwrap();
    std::os::unix::fs::symlink("real.rs", root.join("link-without-language")).unwrap();
    check("symlinks", root, json!({}));
}

#[test]
fn default_excludes_and_tests_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    for directory in [
        "node_modules",
        "nested/node_modules",
        ".git",
        "dist",
        "build",
        "out",
        "bin",
        "obj",
        "target",
        "vendor",
        "__pycache__",
        ".venv",
        "venv",
        "coverage",
        ".next",
        ".nuxt",
    ] {
        write(root, &format!("{directory}/x.js"), "let x = 1;\n");
    }
    for file in [
        "app.min.js",
        "app.min.css",
        "Cargo.lock",
        "package-lock.json",
        "distribution/kept.js",
    ] {
        write(root, file, "{}\n");
    }
    for test in [
        "test/a.rs",
        "tests/b.rs",
        "web/__tests__/c.js",
        "spec/d.rb",
        "e.test.ts",
        "f.spec.ts",
        "g_test.go",
        "h_spec.rb",
        "test_i.py",
        "JTests.cs",
    ] {
        write(root, test, "x\n");
    }
    for other in ["src/k.rs", "testing/l.rs", "test_m.rs", "n_tests.go", "contest/o.rs"] {
        write(root, other, "x\n");
    }
    check("conventions", root, json!({}));
    check("conventions-without-default-excludes", root, json!({"defaultExcludes": false}));
    check("conventions-include-js", root, json!({"include": ["**/*.js"]}));
}

#[test]
fn evidence_order_and_cap_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    for index in 0..MANY {
        write(root, &format!("many/{index:02}.rs"), "fn f() {}\n");
    }
    // Paths are ordered by UTF-16 code units, which puts a character beyond the BMP before U+FF61.
    for name in ["b.go", "a.go", "Z.go", "\u{FF61}.go", "\u{1F600}.go"] {
        write(root, &format!("order/{name}"), "package order\n");
    }
    check("evidence", root, json!({}));
}

#[test]
fn an_empty_revision_writes_its_golden_output() {
    let empty = tempfile::tempdir().unwrap();
    check("empty-revision", empty.path(), json!({}));
    let unrecognized = tempfile::tempdir().unwrap();
    write(unrecognized.path(), "notes.unknownext", "notes\n");
    check("nothing-counted", unrecognized.path(), json!({}));
}
