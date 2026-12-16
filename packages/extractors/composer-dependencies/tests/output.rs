//! composer-dependencies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged. Regenerate with
//! `PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-composer-dependencies --test output`.

use projections_extractor_composer_dependencies::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Copies `from` to `to`, each `*.fixture` file under its real name.
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to.join(&name));
        } else {
            fs::copy(entry.path(), to.join(name.strip_suffix(".fixture").unwrap_or(&name))).unwrap();
        }
    }
}

/// A copy of the fixture `name`.
fn fixture(name: &str) -> tempfile::TempDir {
    let copied = tempfile::tempdir().unwrap();
    copy(&fixtures().join(name), copied.path());
    copied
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
    let definition = json!({"id": "composer", "extractor": "composer-dependencies", "inputs": inputs});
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

/// Rewrites the file at `path` under `root` with `edit`.
fn edit(root: &Path, path: &str, edit: impl FnOnce(String) -> String) {
    let path = root.join(path);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(path, edit(text)).unwrap();
}

#[test]
fn the_storefront_s_two_revisions_and_the_split_framework() {
    for (name, fixture_name) in [
        ("storefront-v1", "storefront/v1"),
        ("storefront-v2", "storefront/v2"),
        ("framework", "framework"),
    ] {
        let copied = fixture(fixture_name);
        check(name, copied.path(), json!({}));
    }
}

#[test]
fn root_and_exclude() {
    let copied = fixture("storefront/v2");
    check("root", copied.path(), json!({"root": "packages"}));
    check("exclude", copied.path(), json!({"exclude": ["packages/search/**"]}));
    check("root-missing", copied.path(), json!({"root": "apps"}));
    check("exclude-invalid", copied.path(), json!({"exclude": "packages"}));
}

#[test]
fn a_lockfile_out_of_date_and_requirements_by_provided_names() {
    let copied = fixture("storefront/v2");
    let root = copied.path();
    edit(root, "composer.json", |text| {
        text.replace(
            "\"monolog/monolog\": \"^3.8\"",
            "\"monolog/monolog\": \"^3.8\",\n        \"nesbot/carbon\": \"^3.0\"",
        )
        .replace("\"guzzlehttp/guzzle\": \"^7.9\",\n", "")
    });
    edit(root, "packages/catalog/composer.json", |text| {
        text.replace(
            "\"acme/support\": \"@dev\",",
            "\"acme/support\": \"@dev\",\n        \"monolog/monolog\": \"^3.8\",",
        )
    });
    check("out-of-date", root, json!({}));
    edit(root, "packages/catalog/composer.json", |text| {
        text.replace("^1.0 || ^2.0 || ^3.0", "^1.0")
    });
    check("provider-rejected", root, json!({}));
}

#[test]
fn several_lockfiles() {
    let copied = fixture("storefront/v2");
    let root = copied.path();
    let lockfile = |name: &str, reference: &str| json!({"packages": [{"name": name, "version": "dev-main", "source": {"type": "git", "url": "https://example.com/sdk.git", "reference": reference}}, {"name": "psr/log", "version": "3.0.3", "dist": {"type": "zip", "url": "https://example.com/log.zip", "reference": ""}}], "packages-dev": [{"name": "phpunit/phpunit", "version": "11.5.2", "dist": {"type": "zip", "url": "https://example.com/phpunit.zip"}}]});
    for (directory, reference) in [("tools/a", "0a1b2c"), ("tools/b", "9f8e7d")] {
        let tool = directory.rsplit('/').next().unwrap();
        write(
            root,
            &format!("{directory}/composer.json"),
            &format!(
                r#"{{"name": "acme/{tool}", "require": {{"acme/sdk": "dev-main", "psr/log": "^3.0", "ext-json": "*"}}, "require-dev": {{"phpunit/phpunit": "^11.0", "php": ">=8.2"}}}}"#
            ),
        );
        write(
            root,
            &format!("{directory}/composer.lock"),
            &lockfile("acme/sdk", reference).to_string(),
        );
    }
    check("several-lockfiles", root, json!({}));
}

#[test]
fn without_a_lockfile() {
    let copied = fixture("storefront/v2");
    let root = copied.path();
    fs::remove_file(root.join("composer.lock")).unwrap();
    edit(root, "composer.json", |text| text.replace("\"packages/*\"", "\"packages/[bc]*\""));
    check("no-lockfile", root, json!({}));
    let framework = fixture("framework");
    let manifest = framework.path().join("composer.json");
    let text = fs::read_to_string(&manifest).unwrap();
    let start = text.find("\"replace\"").unwrap();
    let end = start + text[start..].find('}').unwrap() + 1;
    fs::write(&manifest, format!("{}\"replace\": {{}}{}", &text[..start], &text[end..])).unwrap();
    check("framework-unreplaced", framework.path(), json!({}));
}

#[test]
fn vendor_directories_unreadable_manifests_and_shared_names() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "composer.json",
        "\u{feff}{\"name\": \"Acme/App\", \"type\": \"project\", \"version\": \"1.0.0\", \"config\": {\"vendor-dir\": \"lib/vendor\"}, \"repositories\": {\"tools\": {\"type\": \"path\", \"url\": \"tools/*\"}}, \"require\": {\"php\": \"^8.3\", \"ext-intl\": \"*\", \"acme/cli\": \"@dev\", \"acme/other\": \"*\", \"symfony/polyfill-mbstring\": \"*\"}, \"replace\": {\"symfony/polyfill-mbstring\": \"*\", \"acme/cli\": \"self.version\"}, \"provide\": {\"psr/container-implementation\": \"2.0\"}}",
    );
    write(root, "lib/vendor/acme/thing/composer.json", r#"{"name": "acme/thing"}"#);
    write(
        root,
        "tools/cli/composer.json",
        r#"{"name": "acme/cli", "require": {"acme/other": "^1"}}"#,
    );
    write(root, "tools/copy/composer.json", r#"{"name": "acme/cli"}"#);
    write(root, "tools/template/composer.json", r#"{"name": {{ name }}}"#);
    write(root, "tools/array/composer.json", "[]");
    check("vendor-dir", root, json!({}));
}

#[test]
fn lockfiles_composer_can_t_have_written() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "composer.json", r#"{"name": "acme/app", "require": {"psr/log": "^3"}}"#);
    write(root, "composer.lock", "{\"packages\": [");
    check("lockfile-not-json", root, json!({}));
    write(root, "composer.lock", r#"{"packages": [{"name": "psr/log"}]}"#);
    check("lockfile-unversioned", root, json!({}));
    write(root, "composer.lock", "[]");
    check("lockfile-not-object", root, json!({}));
}

#[test]
fn a_revision_without_composer_json() {
    let empty = tempfile::tempdir().unwrap();
    fs::write(empty.path().join("README.md"), "nothing here\n").unwrap();
    check("absent", empty.path(), json!({}));
}
