//! openrewrite-data-tables' output, pinned: the extraction (or failure) it writes for each fixture and input, byte for
//! byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_openrewrite_data_tables::collect;
use projections_extractor_sdk::{repository_files, testing};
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

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json`, or the failure as `<name>.txt`.
fn check(name: &str, root: &Path, inputs: Value) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let definition = json!({"id": "openrewrite", "extractor": "openrewrite-data-tables", "inputs": inputs});
    let cx = testing::context(&root, definition).with_files(repository_files(&root).unwrap());
    match testing::extract(&cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
}

#[test]
fn fixtures_are_pinned() {
    let fixture = fixtures().join("junit5-migration");
    for side in ["before", "after"] {
        let root = fixture.join(side);
        check(side, &root, json!({"tables": "rewrite"}));
        check(&format!("{side}-found"), &root, json!({}));
        check(&format!("{side}-types"), &root, json!({"tables": "rewrite", "detail": "type"}));
    }
    let root = fixture.join("after");
    check(
        "after-filtered",
        &root,
        json!({"tables": ["rewrite"], "packages": ["org.junit.*"], "projects": {"Larkspur Core": "larkspur-core"}}),
    );
    check(
        "after-file",
        &root,
        json!({"tables": "rewrite/org.openrewrite.java.table.TypeUses.csv", "root": "."}),
    );
    check("after-elsewhere", &root, json!({"tables": "rewrite", "root": "larkspur-core"}));
    check("after-missing", &root, json!({"tables": ["missing"]}));
    check("detail-invalid", &root, json!({"tables": "rewrite", "detail": "method"}));
    check("projects-invalid", &root, json!({"tables": "rewrite", "projects": ["x"]}));
    check("tables-empty", &root, json!({"tables": []}));
    check("root-outside", &root, json!({"tables": "rewrite", "root": "../.."}));
}

const TYPE_USES: &str = "# @name org.openrewrite.java.table.TypeUses\nsourceFile,concreteType\n";
const DEPENDENCIES: &str =
    "# @name org.openrewrite.maven.table.DependenciesInUse\nprojectName,sourceSet,groupId,artifactId,version,scope\n";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn edge_tables_are_pinned() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    write(root, "none/README.md", "no tables\n");
    check("none-found", root, json!({}));

    let cases = tempfile::tempdir().unwrap();
    let cases = cases.path();
    write(cases, "other/notes.csv", "a,b\n1,2\n");
    write(cases, "column/TypeUses.csv", "sourceFile,type\na/src/main/java/A.java,org.x.Y\n");
    write(
        cases,
        "width/TypeUses.csv",
        &format!("{TYPE_USES}a/src/main/java/A.java,org.x.Y,extra\n"),
    );
    write(
        cases,
        "mixed/TypeUses.csv",
        &format!(
            "{TYPE_USES}core\\src\\test\\java\\a\\T.java,org.junit.Test\napp/src/main/java/b/A.java,Unresolved\n../outside/A.java,org.x.Y\n"
        ),
    );
    write(
        cases,
        "mixed/DependenciesInUse.csv",
        &format!(
            "{DEPENDENCIES}core,main,org.junit,junit,4.13.2,test\ncore,test,org.junit,junit,4.13.1,test\nghost,main,org.x,y,,compile\n,main,org.x,z,1,compile\n"
        ),
    );
    write(cases, "mixed/notes.csv", "a\n1\n");
    for (name, tables) in [("other", "other"), ("column", "column"), ("width", "width"), ("mixed", "mixed")] {
        check(&format!("tables-{name}"), cases, json!({"tables": tables}));
    }
    check(
        "tables-mixed-types",
        cases,
        json!({"tables": "mixed", "detail": "type", "packages": ["org"]}),
    );

    let runs = tempfile::tempdir().unwrap();
    let runs = runs.path();
    write(
        runs,
        "target/rewrite/datatables/2026-01-01_10-00-00-000/TypeUses.csv",
        &format!("{TYPE_USES}core/src/main/java/A.java,org.x.Y\n"),
    );
    write(
        runs,
        "target/rewrite/datatables/2026-01-02_10-00-00-000/TypeUses.csv",
        &format!("{TYPE_USES}core/src/main/java/A.java,org.x.Z\n"),
    );
    check("runs-newest", runs, json!({}));
    write(
        runs,
        "target/rewrite/datatables/2026-01-01_10-00-00-000/TypeUses.csv",
        &format!("{TYPE_USES}app/src/main/java/B.java,org.x.Y\n"),
    );
    check("runs-per-module", runs, json!({}));
    write(
        runs,
        "elsewhere/TypeUses.csv",
        &format!("{TYPE_USES}core/src/main/java/A.java,org.x.Y\n"),
    );
    check("runs-ambiguous", runs, json!({}));
}
