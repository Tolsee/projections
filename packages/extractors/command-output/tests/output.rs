//! command-output's output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.
//!
//! It runs real commands, as the CLI's own tests do (packages/cli/tests/extractors.rs): small `/bin/sh` scripts whose
//! output is the same on every Unix, so those cases run only there. Inputs that aren't valid fail before anything
//! runs, so those cases run everywhere.

use projections_extractor_command_output::collect;
use projections_extractor_sdk::{spawn_bounded, testing};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The most a command may print: 256 KiB.
#[cfg(unix)]
const LIMIT: usize = 256 * 1024;
/// The most commands a definition may run.
const MOST: usize = 16;
/// The longest stable command ID.
#[cfg(unix)]
const LONGEST_ID: usize = 100;
/// A variable the tests' environment sets, which a command sees only when the definition grants it.
const GRANTED: &str = "PROJECTIONS_GOLDEN_GREETING";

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

/// Pins what collecting `root` with `inputs`, trusted, writes: the extraction as `<name>.json` (or the failure as
/// `<name>.txt`), and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value) {
    pin(name, root, definition(inputs), true);
}

/// The definition running `inputs`.
fn definition(inputs: Value) -> Value {
    json!({"id": "output", "extractor": "command-output", "inputs": inputs})
}

/// [`check`] for a whole `definition`, trusted or not. Commands run as child processes, with `PATH` and [`GRANTED`]
/// as the environment the extractor is given.
fn pin(name: &str, root: &Path, definition: Value, trusted: bool) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let cx = if trusted {
        testing::trusted(&root, definition)
    } else {
        testing::context(&root, definition)
    };
    let environment = BTreeMap::from([
        ("PATH".to_owned(), std::env::var("PATH").unwrap_or_default()),
        (GRANTED.to_owned(), "hello from the environment".to_owned()),
    ]);
    let cx = cx
        .with_environment(environment)
        .with_tools(|call| spawn_bounded(call.argv, call.cwd, call.stdin, call.environment, call.max_stdout));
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

/// A command that runs `script` with `/bin/sh`.
fn sh(id: &str, script: &str) -> Value {
    json!({"id": id, "label": id, "command": ["/bin/sh", "-c", script]})
}

#[cfg(unix)]
fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, text).unwrap();
}

#[cfg(unix)]
#[test]
fn every_command_writes_its_golden_output() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    write(root, "marker.txt", "the revision's own file\n");
    write(root, "sub/nested.txt", "nested\n");
    // The CLI's own cases: prose, and the environment a command sees for color.
    check(
        "cli",
        root,
        json!({"commands": [
            {"id": "plain", "label": "Plain", "presentation": "prose", "command": ["/bin/sh", "-c", "printf 'hello\\n'"]},
            {"id": "ansi", "label": "Environment", "command": ["/bin/sh", "-c", "printf '%s:%s' \"$NO_COLOR\" \"$TERM\""]},
        ]}),
    );
    check(
        "presentations",
        root,
        json!({"commands": [
            {"id": "default", "label": "Default", "command": ["/bin/sh", "-c", "printf 'a\\n'"]},
            {"id": "prose", "label": "Prose", "presentation": "prose", "command": ["/bin/sh", "-c", "printf 'b\\n'"]},
            {"id": "formatted", "label": "Formatted", "presentation": "formatted", "command": ["/bin/sh", "-c", "printf 'c\\n'"]},
        ]}),
    );
    // Entities are in the order the commands are given, not by ID.
    check(
        "order",
        root,
        json!({"commands": [sh("zeta", "printf z"), sh("alpha", "printf a"), sh("mu", "printf m")]}),
    );
    check("empty-output", root, json!({"commands": [sh("quiet", "true")]}));
    // Tabs, line breaks and carriage returns are text, and trailing whitespace is kept exactly.
    check(
        "whitespace",
        root,
        json!({"commands": [sh("spacing", "printf 'a\\tb\\r\\n  c  \\n\\n'"), sh("unterminated", "printf 'no newline'")]}),
    );
    // Beyond the C1 controls, any character is text: a no-break space, accents, an emoji.
    check(
        "unicode",
        root,
        json!({"commands": [sh("text", "printf 'caf\\303\\251 \\302\\240 \\360\\237\\230\\200\\n'")]}),
    );
    // A command runs in the revision's root, without a shell unless it runs one.
    check(
        "runs-in-the-root",
        root,
        json!({"commands": [
            {"id": "cat", "label": "cat", "command": ["cat", "marker.txt", "sub/nested.txt"]},
            sh("relative", "cd sub && cat nested.txt"),
        ]}),
    );
    // Arguments are passed as they are, never split or expanded.
    check(
        "argv",
        root,
        json!({"commands": [{"id": "args", "label": "args", "command": ["/bin/sh", "-c", "printf '[%s]' \"$@\"", "sh", "two words", "*", "$HOME"]}]}),
    );
    check(
        "environment",
        root,
        json!({"commands": [sh("environment", &format!("printf '%s|%s|%s|%s|%s|%s|%s' \"$NO_COLOR\" \"$TERM\" \"$LANG\" \"$LC_ALL\" \"$TZ\" \"$HOME\" \"${GRANTED}\""))]}),
    );
    let mut granted = definition(json!({"commands": [sh("granted", &format!("printf '%s' \"${GRANTED}\""))]}));
    granted["execution"] = json!({"environment": [GRANTED]});
    pin("environment-granted", root, granted, true);
    // stderr is diagnostic, never output.
    check(
        "stderr",
        root,
        json!({"commands": [sh("noisy", "printf 'out\\n'; printf 'warning: on stderr\\n' >&2")]}),
    );
    let most: Vec<Value> = (0..MOST)
        .map(|index| sh(&format!("c{index:02}"), &format!("printf {index}")))
        .collect();
    check("most-commands", root, json!({"commands": most}));
    let id = format!("A{}", "b.-_9".repeat(LONGEST_ID).chars().take(LONGEST_ID - 1).collect::<String>());
    check("longest-id", root, json!({"commands": [sh(&id, "printf long")]}));
    check(
        "several-lines",
        root,
        json!({"commands": [sh("lines", "i=0; while [ $i -lt 3 ]; do printf 'line %s\\n' $i; i=$((i+1)); done")]}),
    );
}

#[cfg(unix)]
#[test]
fn every_failure_while_running_writes_its_golden_failure() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    check("control-character", root, json!({"commands": [sh("bad", "printf '\\001'")]}));
    check(
        "escape-sequence",
        root,
        json!({"commands": [sh("color", "printf '\\033[31mred\\033[0m'")]}),
    );
    check("delete-character", root, json!({"commands": [sh("delete", "printf 'a\\177'")]}));
    check("c1-first", root, json!({"commands": [sh("c1", "printf '\\302\\200'")]}));
    check("c1-last", root, json!({"commands": [sh("c1", "printf '\\302\\237'")]}));
    check("not-utf8", root, json!({"commands": [sh("bytes", "printf '\\377'")]}));
    check(
        "oversize",
        root,
        json!({"commands": [sh("big", &format!("head -c {} /dev/zero | tr '\\000' a", LIMIT + 1))]}),
    );
    let mut bounded = definition(json!({"commands": [sh("hello", "printf hello")]}));
    bounded["execution"] = json!({"maxOutputBytes": 4});
    pin("max-output-bytes", root, bounded, true);
    check(
        "nonzero-exit",
        root,
        json!({"commands": [sh("broken", "printf 'partial\\n'; printf 'it broke\\n' >&2; exit 3")]}),
    );
    check(
        "missing-tool",
        root,
        json!({"commands": [{"id": "missing", "label": "Missing", "command": ["projections-golden-no-such-tool", "--version"]}]}),
    );
    // The commands run in order, and the first failure stops them: the next never runs.
    check(
        "first-failure-stops",
        root,
        json!({"commands": [sh("fine", "printf fine"), sh("bad", "printf '\\001'"), sh("after", "touch ran")]}),
    );
    assert!(!root.join("ran").exists());
}

#[cfg(unix)]
#[test]
fn an_empty_revision_writes_its_golden_output() {
    let empty = tempfile::tempdir().unwrap();
    // What the commands print is what it describes, so it is present in a revision without files.
    check(
        "empty-revision",
        empty.path(),
        json!({"commands": [sh("greeting", "printf 'hello\\n'")]}),
    );
}

#[test]
fn every_invalid_input_writes_its_golden_failure() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    let valid = || sh("valid", "touch ran");
    let one = |command: Value| json!({"commands": [command]});
    check("commands-missing", root, json!({}));
    check("commands-null", root, json!({"commands": null}));
    check("commands-not-array", root, json!({"commands": "printf hello"}));
    check("commands-empty", root, json!({"commands": []}));
    let too_many: Vec<Value> = (0..=MOST).map(|index| sh(&format!("c{index}"), "true")).collect();
    check("commands-too-many", root, json!({"commands": too_many}));
    check("command-not-object", root, one(json!("printf hello")));
    check("id-missing", root, one(json!({"label": "L", "command": ["true"]})));
    check("id-not-text", root, one(json!({"id": 7, "label": "L", "command": ["true"]})));
    check("id-empty", root, one(json!({"id": "", "label": "L", "command": ["true"]})));
    check(
        "id-leading-dot",
        root,
        one(json!({"id": ".hidden", "label": "L", "command": ["true"]})),
    );
    check("id-leading-dash", root, one(json!({"id": "-x", "label": "L", "command": ["true"]})));
    check("id-space", root, one(json!({"id": "two words", "label": "L", "command": ["true"]})));
    check("id-slash", root, one(json!({"id": "a/b", "label": "L", "command": ["true"]})));
    check(
        "id-too-long",
        root,
        one(json!({"id": "a".repeat(101), "label": "L", "command": ["true"]})),
    );
    check(
        "id-duplicate",
        root,
        json!({"commands": [sh("same", "true"), sh("other", "true"), sh("same", "true")]}),
    );
    // A duplicate ID is the error before anything else of its command.
    check(
        "id-duplicate-before-label",
        root,
        json!({"commands": [sh("same", "true"), {"id": "same", "label": 7, "command": []}]}),
    );
    check("label-missing", root, one(json!({"id": "a", "command": ["true"]})));
    check("label-not-text", root, one(json!({"id": "a", "label": ["L"], "command": ["true"]})));
    check(
        "presentation-not-text",
        root,
        one(json!({"id": "a", "label": "L", "presentation": 7, "command": ["true"]})),
    );
    check(
        "presentation-null",
        root,
        one(json!({"id": "a", "label": "L", "presentation": null, "command": ["true"]})),
    );
    check(
        "presentation-unknown",
        root,
        one(json!({"id": "a", "label": "L", "presentation": "markdown", "command": ["true"]})),
    );
    check(
        "presentation-case",
        root,
        one(json!({"id": "a", "label": "L", "presentation": "Prose", "command": ["true"]})),
    );
    check("command-missing", root, one(json!({"id": "a", "label": "L"})));
    check(
        "command-shell-string",
        root,
        one(json!({"id": "a", "label": "L", "command": "printf hello"})),
    );
    check("command-empty", root, one(json!({"id": "a", "label": "L", "command": []})));
    check(
        "command-argument-not-text",
        root,
        one(json!({"id": "a", "label": "L", "command": ["printf", 7]})),
    );
    check(
        "command-argument-empty",
        root,
        one(json!({"id": "a", "label": "L", "command": ["printf", ""]})),
    );
    check(
        "command-argument-nul",
        root,
        one(json!({"id": "a", "label": "L", "command": ["printf", "a\u{0}b"]})),
    );
    check(
        "command-program-empty",
        root,
        one(json!({"id": "a", "label": "L", "command": [""]})),
    );
    // A command's fields are read in one order: id, label, presentation, command.
    check(
        "first-invalid-field-fails",
        root,
        one(json!({"id": 7, "label": 7, "presentation": 7, "command": 7})),
    );
    // Every command is read before any runs: a valid one before an invalid one never runs.
    check(
        "invalid-after-valid",
        root,
        json!({"commands": [valid(), {"id": "b", "label": "B", "command": []}]}),
    );
    assert!(!root.join("ran").exists());
}

#[test]
fn untrusted_writes_its_golden_failure() {
    let repo = tempfile::tempdir().unwrap();
    let root = repo.path();
    // Without --trust nothing runs, once the commands are read.
    pin(
        "untrusted",
        root,
        definition(json!({"commands": [sh("valid", "touch ran")]})),
        false,
    );
    assert!(!root.join("ran").exists());
    // An input that isn't valid is the error first.
    pin(
        "untrusted-invalid",
        root,
        definition(json!({"commands": [{"id": "a", "label": "L", "command": []}]})),
        false,
    );
}
