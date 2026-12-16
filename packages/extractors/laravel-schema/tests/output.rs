//! laravel-schema's output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_laravel_schema::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap()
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
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let files = repository_files(&root).unwrap();
    let definition = json!({"id": "subject", "extractor": EXTRACTOR, "inputs": inputs});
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

/// Copies the directory `from` to `to`, creating it.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &target),
            false => {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, text).unwrap();
}

const EXTRACTOR: &str = "laravel-schema";

const NOTES: &str = "<?php\nreturn new class extends Illuminate\\Database\\Migrations\\Migration {\n    public function up(): void\n    {\n        Schema::create('notes', function ($table) {\n            $table->id();\n            $table->string('body')->nullable();\n            $table->foreignId('user_id')->constrained()->cascadeOnDelete();\n        });\n    }\n};\n";

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    for revision in ["v1", "v2"] {
        check(
            &format!("helpdesk-{revision}"),
            &fixtures().join("helpdesk").join(revision),
            json!({}),
        );
    }
    check("squashed", &fixtures().join("squashed"), json!({}));
    check(
        "squashed-dump",
        &fixtures().join("squashed"),
        json!({"dump": "database/schema/mysql-schema.sql"}),
    );
    check(
        "squashed-dump-missing",
        &fixtures().join("squashed"),
        json!({"dump": "database/schema/pgsql-schema.sql"}),
    );
    check(
        "helpdesk-application-dot",
        &fixtures().join("helpdesk/v2"),
        json!({"application": "."}),
    );
    check("application-not-text", &fixtures().join("helpdesk/v2"), json!({"application": 42}));
    check("paths-not-text", &fixtures().join("helpdesk/v2"), json!({"paths": [1]}));

    let extra = tempfile::tempdir().unwrap();
    copy(&fixtures().join("helpdesk/v1"), extra.path());
    write(
        extra.path(),
        "modules/notes/migrations/2024_06_01_000000_create_notes_table.php",
        NOTES,
    );
    check("paths", extra.path(), json!({"paths": "./modules/notes/migrations/"}));
    check("paths-list", extra.path(), json!({"paths": ["modules/notes/migrations"]}));

    let dumps = tempfile::tempdir().unwrap();
    copy(&fixtures().join("squashed"), dumps.path());
    write(
        dumps.path(),
        "database/schema/sqlite-schema.sql",
        "CREATE TABLE \"notes\" (\"id\" integer primary key);\n",
    );
    check("dumps-default-connection", dumps.path(), json!({}));
    fs::remove_file(dumps.path().join("config/database.php")).unwrap();
    check("dumps-several", dumps.path(), json!({}));
    check("dumps-chosen", dumps.path(), json!({"dump": "database/schema/sqlite-schema.sql"}));

    let monorepo = tempfile::tempdir().unwrap();
    copy(&fixtures().join("helpdesk/v2"), &monorepo.path().join("apps/helpdesk"));
    copy(&fixtures().join("squashed"), &monorepo.path().join("apps/squashed"));
    write(
        monorepo.path(),
        "packages/audit/composer.json",
        r#"{"require": {"illuminate/database": "^11.0"}}"#,
    );
    write(
        monorepo.path(),
        "packages/audit/database/migrations/2024_01_01_000000_create_audits_table.php",
        NOTES,
    );
    write(
        monorepo.path(),
        "apps/helpdesk/tests/fixtures/database/migrations/2024_01_01_000000_create_notes_table.php",
        NOTES,
    );
    check("monorepo", monorepo.path(), json!({}));
    check("monorepo-application", monorepo.path(), json!({"application": "apps/squashed"}));
    check(
        "monorepo-paths",
        monorepo.path(),
        json!({"paths": "packages/audit/database/migrations"}),
    );

    let empty = tempfile::tempdir().unwrap();
    check("empty", empty.path(), json!({}));
}
