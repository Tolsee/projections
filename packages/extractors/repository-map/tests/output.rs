//! repository-map's output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_repository_map::collect;
use projections_extractor_sdk::{Context, repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// How many of a file's first bytes are read for a NUL, which makes it binary, as Git decides.
const SNIFFED: usize = 8000;
/// The most of a file read to count its lines: 256 MiB.
#[cfg(unix)]
const LINE_BYTES: u64 = 256 * 1024 * 1024;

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
    pin(
        name,
        root,
        json!({"id": "map", "extractor": "repository-map", "inputs": inputs}),
        None,
    );
}

/// [`check`] for a whole `definition`, with `files` as the revision's files when given (else those under `root`).
fn pin(name: &str, root: &Path, definition: Value, files: Option<Vec<String>>) {
    let root = root.canonicalize().unwrap();
    let files = files.unwrap_or_else(|| repository_files(&root).unwrap());
    record(name, &root, &testing::context(&root, definition).with_files(files));
}

/// [`pin`] for a revision whose files the runner listed in `listing`, a JSON array of paths, as it does for every
/// built-in (`repository.files.file`).
fn pin_listed(name: &str, root: &Path, definition: Value, listing: &Path) {
    let root = root.canonicalize().unwrap();
    let mut request = testing::request(&root, definition, false);
    request["repository"]["files"] = json!({"file": listing.canonicalize().unwrap()});
    let cx = Context::new("repository-map", request)
        .unwrap()
        .with_environment(Default::default());
    record(name, &root, &cx);
}

/// Writes what collecting with `cx` gives, examining `root`: a failure names the root as `<root>`, so its golden is
/// the same wherever it runs.
fn record(name: &str, root: &Path, cx: &Context) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    match testing::extract(cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(
            &goldens.join(format!("{name}.txt")),
            &format!("{error:#}\n").replace(&root.display().to_string(), "<root>"),
        ),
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

/// The repository the CLI's own test maps (packages/cli/tests/extractors.rs), with its literal-bracket file.
fn cli_fixture(root: &Path) {
    write(root, "src/app.ts", "const a = 1;\n");
    write(root, "src/deep/lib.ts", "export {};\n");
    write(root, "README.md", "hello\n");
    write(root, "src/[literal].ts", "[]\n");
}

#[test]
fn the_cli_tests_cases_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    cli_fixture(root);
    check(
        "cli-include-and-exclude",
        root,
        json!({"include": ["src/**/*.ts"], "exclude": ["**/deep/**"]}),
    );
    // Brackets are literal characters, not a class.
    check("cli-literal", root, json!({"include": ["src/[literal].ts"]}));
    write(root, "bin/blob.dat", "a\0b");
    write(root, "notes.txt", "one\ntwo");
    check("cli-lines", root, json!({"lines": true}));
    check("cli-default", root, json!({}));
}

#[test]
fn every_input_writes_its_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "src/main.rs", "fn main() {}\n");
    write(root, "src/lib/mod.rs", "pub mod a;\n");
    write(root, "src/lib/a.rs", "pub fn a() {}\n");
    write(root, "docs/guide/intro.md", "# Intro\n\nHello.\n");
    write(root, "docs/guide/screenshot.snap", "snapshot\n");
    write(root, "web/app.ts", "export const app = 1;\n");
    write(root, "web/app.test.ts", "test();\n");
    write(root, "Makefile", "all:\n\techo\n");
    check("inputs-none", root, json!({}));
    check("inputs-empty", root, json!({"include": [], "exclude": []}));
    check("include", root, json!({"include": ["src/**", "docs/**"]}));
    check("include-one-segment", root, json!({"include": ["src/*"]}));
    check("include-question-mark", root, json!({"include": ["web/app.?s"]}));
    check("include-nothing-matches", root, json!({"include": ["nowhere/**"]}));
    check("exclude", root, json!({"exclude": ["**/*.snap", "web/**"]}));
    check("exclude-everything", root, json!({"exclude": ["**"]}));
    check(
        "include-and-exclude",
        root,
        json!({"include": ["src/**", "docs/**"], "exclude": ["**/*.snap", "src/lib/**"]}),
    );
    check("lines-true", root, json!({"lines": true}));
    check("lines-false", root, json!({"lines": false}));
    check("lines-null", root, json!({"lines": null}));
    check(
        "every-input",
        root,
        json!({"include": ["src/**", "web/**"], "exclude": ["**/*.test.*"], "lines": true}),
    );
}

#[test]
fn every_invalid_input_writes_its_golden_failure() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    cli_fixture(root);
    check("lines-not-boolean", root, json!({"lines": "yes"}));
    check("lines-number", root, json!({"lines": 1}));
    check("include-not-array", root, json!({"include": "src/**"}));
    check("include-null", root, json!({"include": null}));
    check("include-entry-not-text", root, json!({"include": [7]}));
    check("include-empty-pattern", root, json!({"include": [""]}));
    check("exclude-not-array", root, json!({"exclude": {"src": true}}));
    check("exclude-entry-not-text", root, json!({"exclude": [null]}));
    // Inputs are read in one order: include, exclude, lines; the first that isn't valid is the error.
    check("first-invalid-input-fails", root, json!({"lines": 1, "exclude": 1, "include": 1}));
    check("second-invalid-input-fails", root, json!({"lines": 1, "exclude": 1}));
}

#[test]
fn line_counts_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "empty.txt", "");
    write(root, "terminated.txt", "one\ntwo\n");
    write(root, "unterminated.txt", "one\ntwo");
    write(root, "blank-lines.txt", "\n\n");
    write(root, "crlf.txt", "one\r\ntwo\r\n");
    write(root, "carriage-returns.txt", "one\rtwo\r");
    write(root, "binary.bin", b"a\0b\n");
    // A NUL at the last byte sniffed makes a file binary; one just past it doesn't.
    let mut sniffed = b"x\n".repeat(SNIFFED / 2);
    sniffed[SNIFFED - 1] = 0;
    write(root, "nul-at-limit.dat", &sniffed);
    let mut late = b"x\n".repeat(SNIFFED / 2);
    late.extend_from_slice(b"\0\nlast");
    write(root, "nul-past-limit.dat", &late);
    write(root, "utf8.txt", "caf\u{e9}\n\u{1F600}\n");
    check("lines", root, json!({"lines": true}));
    check("lines-off", root, json!({}));
}

#[test]
fn git_directories_and_nesting_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, ".git/HEAD", "ref: refs/heads/main\n");
    write(root, ".git/objects/ab/cdef", "blob\n");
    write(root, "vendor/lib/.git/config", "[core]\n");
    write(root, ".gitignore", "target/\n");
    write(root, ".github/workflows/ci.yml", "on: push\n");
    write(root, "a.git/kept.txt", "kept\n");
    write(root, "x.git", "kept\n");
    write(root, "one/two/three/four/five/deep.txt", "deep\n");
    write(root, "one/two/sibling.txt", "sibling\n");
    write(root, "one/top.txt", "top\n");
    write(root, "Zed/upper.txt", "upper\n");
    write(root, "\u{e9}t\u{e9}/caf\u{e9}.txt", "accents\n");
    write(root, "with space/file name.txt", "spaces\n");
    write(root, "root.txt", "root\n");
    check("git-and-nesting", root, json!({}));
    check("git-and-nesting-lines", root, json!({"lines": true}));
    // A glob can't bring a .git path back.
    check("git-included", root, json!({"include": ["**/.git/**", "**/HEAD"]}));
}

#[cfg(unix)]
#[test]
fn symlinks_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "real.txt", "one\ntwo\n");
    write(root, "dir/inner.txt", "inner\n");
    std::os::unix::fs::symlink("real.txt", root.join("link.txt")).unwrap();
    std::os::unix::fs::symlink("missing.txt", root.join("dangling.txt")).unwrap();
    std::os::unix::fs::symlink("dir", root.join("dir-link")).unwrap();
    std::os::unix::fs::symlink("../real.txt", root.join("dir/up.txt")).unwrap();
    check("symlinks", root, json!({}));
    // A symlink isn't followed, so its lines aren't counted.
    check("symlinks-lines", root, json!({"lines": true}));
}

#[test]
fn the_entity_limit_writes_its_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "a/b/one.txt", "1\n");
    write(root, "a/two.txt", "2\n");
    write(root, "c/three.txt", "3\n");
    let limited = |limit: Value| json!({"id": "map", "extractor": "repository-map", "inputs": {}, "execution": {"maxEntities": limit}});
    // Seven entities: the root, a, a/b, c and the three files.
    pin("limit-exactly", root, limited(json!(7)), None);
    pin("limit-one-under", root, limited(json!(6)), None);
    // The first file brings the root, a, a/b and itself: four entities.
    pin("limit-first-file", root, limited(json!(3)), None);
    pin("limit-zero", root, limited(json!(0)), None);
    // A limit that isn't a whole number is the default.
    pin("limit-not-a-number", root, limited(json!("2")), None);
    pin("limit-negative", root, limited(json!(-1)), None);
    // Files excluded don't count toward it.
    let mut narrowed = limited(json!(3));
    narrowed["inputs"] = json!({"exclude": ["a/**"]});
    pin("limit-narrowed", root, narrowed, None);
}

#[test]
fn listed_files_write_their_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "here.txt", "here\n");
    write(root, "src/also.txt", "also\n");
    let definition = || json!({"id": "map", "extractor": "repository-map", "inputs": {"lines": true}});
    let listed = |files: &[&str]| Some(files.iter().map(|file| (*file).to_owned()).collect());
    // A listed file that isn't on disk is left off the map.
    pin(
        "listed-missing",
        root,
        definition(),
        listed(&["gone/away.txt", "here.txt", "src/also.txt"]),
    );
    // A path that leaves the repository fails.
    pin("listed-outside", root, definition(), listed(&["../outside.txt", "here.txt"]));
    pin("listed-rooted", root, definition(), listed(&["/rooted.txt", "here.txt"]));
    // Only the files the revision lists are mapped, though others are on disk.
    pin("listed-subset", root, definition(), listed(&["src/also.txt"]));
}

#[test]
fn an_empty_revision_writes_its_golden_output() {
    let empty = tempfile::tempdir().unwrap();
    check("empty-revision", empty.path(), json!({}));
    check("empty-revision-lines", empty.path(), json!({"lines": true}));
    let git_only = tempfile::tempdir().unwrap();
    write(git_only.path(), ".git/HEAD", "ref: refs/heads/main\n");
    check("git-only", git_only.path(), json!({}));
}

/// When a revision has several errors, the extraction fails with the one its earliest file meets: a path that leaves
/// the repository, then a file whose lines can't be read, then the entity limit, file by file. The revision's file list
/// is read before any input.
#[test]
fn the_first_of_several_errors_writes_its_golden_failure() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "a.txt", "a\n");
    write(root, "b.txt", "b\n");
    let limited =
        |limit: usize| json!({"id": "map", "extractor": "repository-map", "inputs": {"lines": true}, "execution": {"maxEntities": limit}});
    let listed = |files: &[&str]| Some(files.iter().map(|file| (*file).to_owned()).collect());
    // The first file leaves the repository, before the second passes the limit.
    pin(
        "precedence-outside-before-limit",
        root,
        limited(2),
        listed(&["../outside.txt", "a.txt", "b.txt"]),
    );
    // The first file passes the limit, before a later one leaves the repository.
    pin(
        "precedence-limit-before-outside",
        root,
        limited(1),
        listed(&["a.txt", "b/../c.txt"]),
    );

    let elsewhere = tempfile::tempdir().unwrap();
    let listing = elsewhere.path().join("files.json");
    fs::write(&listing, r#"["../outside.txt"]"#).unwrap();
    let mut invalid = limited(1);
    invalid["inputs"] = json!({"lines": "yes", "include": 7});
    pin_listed("precedence-listing-before-inputs", root, invalid, &listing);
}

/// [`the_first_of_several_errors_writes_its_golden_failure`] for a file whose lines can't be read: one larger than the
/// most it reads, made sparse.
#[cfg(unix)]
#[test]
fn an_unreadable_file_among_several_errors_writes_its_golden_failure() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    let limited =
        |limit: usize| json!({"id": "map", "extractor": "repository-map", "inputs": {"lines": true}, "execution": {"maxEntities": limit}});
    let listed = |files: &[&str]| Some(files.iter().map(|file| (*file).to_owned()).collect());
    write(root, "a.txt", "a\n");
    write(root, "c.txt", "c\n");
    fs::File::create(root.join("b.bin")).unwrap().set_len(LINE_BYTES + 1).unwrap();
    fs::File::create(root.join("0.bin")).unwrap().set_len(LINE_BYTES + 1).unwrap();
    // The first file can't be read, before the second passes the limit.
    pin("precedence-unreadable-before-limit", root, limited(2), listed(&["0.bin", "a.txt"]));
    // The first file passes the limit, before a later one can't be read.
    pin("precedence-limit-before-unreadable", root, limited(1), listed(&["a.txt", "b.bin"]));
    // A file that can't be read, before a later one leaves the repository.
    pin(
        "precedence-unreadable-before-outside",
        root,
        limited(10),
        listed(&["0.bin", "a.txt", "b/../c.txt"]),
    );
    // A file that leaves the repository, before a later one that can't be read.
    pin(
        "precedence-outside-before-unreadable",
        root,
        limited(10),
        listed(&["../outside.txt", "b.bin"]),
    );
    // Without inputs.lines nothing is read: the limit is the error.
    let mut unread = limited(2);
    unread["inputs"] = json!({});
    pin("precedence-unread-limit", root, unread, listed(&["0.bin", "a.txt", "b.bin"]));
}
