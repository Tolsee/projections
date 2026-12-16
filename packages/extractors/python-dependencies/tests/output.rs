//! python-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged. Regenerate with
//! `PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-python-dependencies --test output`.

use projections_extractor_python_dependencies::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Copies `from` to `to`.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to.join(entry.file_name()));
        } else {
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

/// An empty scratch directory `name`, with a copy of the fixtures `copied` in it.
fn scratch(name: &str, copied: &[&str]) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/python-dependencies-output")
        .join(format!("{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    for fixture in copied {
        copy(&fixtures().join(fixture), &root.join(fixture));
    }
    root.canonicalize().unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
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
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "python", "extractor": "python-dependencies", "inputs": inputs});
    let cx = testing::context(root, definition).with_files(files);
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

#[test]
fn each_manager_s_fixture_under_each_root() {
    let root = scratch("managers", &["uv-workspace", "poetry", "pdm", "requirements"]);
    for name in ["uv-workspace", "poetry", "pdm", "requirements"] {
        check(name, &root, json!({"root": name}));
    }
    check("uv-member", &root, json!({"root": "uv-workspace/packages/api"}));
    check(
        "requirements-dev",
        &root,
        json!({"root": "requirements", "requirements": ["requirements-dev.txt"]}),
    );
    check(
        "requirements-none",
        &root,
        json!({"root": "requirements", "requirements": ["missing/*.txt"]}),
    );
    check("poetry-as-pdm", &root, json!({"root": "poetry", "manager": "pdm"}));
    check(
        "poetry-as-requirements",
        &root,
        json!({"root": "poetry", "manager": "requirements"}),
    );
    check("manager-invalid", &root, json!({"root": "poetry", "manager": "pip"}));
    check("absent", &root, json!({"root": "flask-app"}));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn several_lockfiles() {
    let root = scratch("several", &["uv-workspace", "poetry", "pdm"]);
    let uv = fs::read_to_string(root.join("uv-workspace/uv.lock")).unwrap();
    let pdm = fs::read_to_string(root.join("pdm/pdm.lock")).unwrap();
    // The manifest configures Poetry, so poetry.lock is read beside uv.lock.
    write(&root, "poetry/uv.lock", &uv);
    check("several-configured", &root, json!({"root": "poetry"}));
    write(&root, "poetry/pdm.lock", &pdm);
    write(
        &root,
        "mixed/pyproject.toml",
        "[project]\nname = \"mixed\"\ndependencies = [\"click\"]\n",
    );
    write(&root, "mixed/uv.lock", &uv);
    write(&root, "mixed/pdm.lock", &pdm);
    check("several-unconfigured", &root, json!({"root": "mixed"}));
    check("several-named", &root, json!({"root": "mixed", "manager": "pdm"}));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn projects_without_a_lockfile_or_a_manifest() {
    let root = scratch("partial", &[]);
    write(
        &root,
        "unlocked/pyproject.toml",
        "[project]\nname = \"App\"\nversion = \"1.0\"\nrequires-python = \">=3.11\"\ndependencies = [\"httpx[socks]>=0.27; python_version >= '3.11'\", \"Click\"]\n\n[project.optional-dependencies]\npostgres = [\"psycopg>=3.2\"]\n\n[dependency-groups]\ntest = [\"pytest>=8\"]\n\n[build-system]\nrequires = [\"hatchling>=1.25\", \"hatch-vcs\"]\nbuild-backend = \"hatchling.build\"\n\n[tool.uv]\npackage = true\n",
    );
    check("unlocked", &root, json!({"root": "unlocked"}));
    let poetry = fs::read_to_string(fixtures().join("poetry/poetry.lock")).unwrap();
    write(&root, "lock-only/poetry.lock", &poetry);
    check("lockfile-only", &root, json!({"root": "lock-only"}));
    write(
        &root,
        "pins-only/requirements.txt",
        "attrs==24.2.0\nrequests>=2\n-e ./local\nurllib3==2.2.3  # via requests\n",
    );
    check("requirements-only", &root, json!({"root": "pins-only"}));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn files_a_manager_can_t_have_written() {
    let root = scratch("broken", &[]);
    write(&root, "manifest/pyproject.toml", "[project\nname = \"app\"\n");
    check("manifest-not-toml", &root, json!({"root": "manifest"}));
    write(
        &root,
        "python/pyproject.toml",
        "[project]\nname = \"app\"\nrequires-python = \">=3.11,,\"\n",
    );
    check("requires-python-malformed", &root, json!({"root": "python"}));
    write(&root, "lock/pyproject.toml", "[project]\nname = \"app\"\n");
    write(&root, "lock/uv.lock", "version = 1\n[[package]\n");
    check("lockfile-not-toml", &root, json!({"root": "lock"}));
    let _ = fs::remove_dir_all(&root);
}
