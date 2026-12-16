//! php-public-api's output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_php_public_api::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A fresh directory under the workspace's target directory, canonical.
fn scratch(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/php-public-api-output")
        .join(format!("{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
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
        .filter(|file| !file.starts_with("goldens/"))
        .collect();
    let definition = json!({"id": "api", "extractor": "php-public-api", "inputs": inputs});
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

const AUTOLOADS: &str = r#"{
    "name": "acme/kit",
    "autoload": {
        "psr-0": {"Acme_Legacy_": "lib/"},
        "classmap": ["classes/"],
        "files": ["src/functions.php"],
        "psr-4": {"Acme\\Kit\\": ["src/", "extra/"]},
        "exclude-from-classmap": ["classes/Skipped.php"]
    },
    "autoload-dev": {"psr-4": {"Acme\\Kit\\Tests\\": "tests/"}}
}"#;

#[test]
fn every_fixture_and_input_writes_its_golden_output() {
    let ledgerkit = fixtures().join("ledgerkit");
    check("ledgerkit-v1", &ledgerkit.join("v1"), json!({}));
    check("ledgerkit-v2", &ledgerkit.join("v2"), json!({}));
    check(
        "ledgerkit-formats",
        &ledgerkit.join("v2"),
        json!({"namespaces": ["Acme\\Ledger\\Formats"]}),
    );
    check(
        "ledgerkit-namespaces",
        &ledgerkit.join("v2"),
        json!({"namespaces": ["\\Acme\\Ledger\\Formats\\", "Acme\\Ledger\\Concerns"]}),
    );
    check("ledgerkit-root", &fixtures(), json!({"root": "ledgerkit/v2"}));
    check("broken", &fixtures().join("broken"), json!({}));
    check("absent", &ledgerkit.join("v1/src"), json!({}));
    check("absent-root", &fixtures(), json!({"root": "missing"}));
    check("invalid-namespace", &ledgerkit.join("v1"), json!({"namespaces": ["Acme Ledger"]}));
    check("invalid-empty-namespace", &ledgerkit.join("v1"), json!({"namespaces": ["\\"]}));
    check("invalid-namespaces", &ledgerkit.join("v1"), json!({"namespaces": "Acme"}));
    check("invalid-root", &ledgerkit.join("v1"), json!({"root": "../v2"}));

    let cases: [(&str, &[(&str, &str)]); 5] = [
        (
            "autoloads",
            &[
                ("composer.json", AUTOLOADS),
                (
                    "lib/Acme/Legacy/Widget.php",
                    "<?php\nclass Acme_Legacy_Widget { public function render(): string { return ''; } }\n",
                ),
                (
                    "classes/Mapper.php",
                    "<?php\nnamespace Acme\\Kit\\Classes;\nfinal class Mapper { public const VERSION = '1'; }\n",
                ),
                ("classes/Skipped.php", "<?php\nclass Skipped {}\n"),
                (
                    "src/functions.php",
                    "<?php\nnamespace Acme\\Kit;\nfunction slug(string $text, string $separator = '-'): string { return $text; }\nconst DEFAULT_LOCALE = 'en';\n",
                ),
                (
                    "src/Client.php",
                    "<?php\nnamespace Acme\\Kit;\n/** @internal */\nclass Hidden {}\nabstract class Client implements \\Countable {\n    protected int $retries = 3;\n    private string $secret = '';\n    abstract protected function send(array $payload): ?Response;\n    public static function make(int|string ...$options): static { return new static(); }\n    public function count(): int { return 0; }\n}\n",
                ),
                (
                    "extra/Response.php",
                    "<?php\nnamespace Acme\\Kit;\nenum Response: string { case Ok = 'ok'; case Failed = 'failed'; public function ok(): bool { return $this === self::Ok; } }\n",
                ),
                (
                    "extra/Duplicate.php",
                    "<?php\nnamespace Acme\\Kit;\nenum Response: string { case Ok = 'ok'; }\n",
                ),
                ("tests/ClientTest.php", "<?php\nnamespace Acme\\Kit\\Tests;\nclass ClientTest {}\n"),
            ],
        ),
        (
            "no-autoload",
            &[(
                "composer.json",
                r#"{"name": "acme/tools", "require-dev": {"phpunit/phpunit": "^11"}}"#,
            )],
        ),
        ("invalid-manifest", &[("composer.json", "{\"name\": \"acme/kit\",\n")]),
        ("manifest-not-object", &[("composer.json", "[\"acme/kit\"]\n")]),
        (
            "traits-and-interfaces",
            &[
                (
                    "composer.json",
                    r#"{"name": "acme/shapes", "autoload": {"psr-4": {"Acme\\Shapes\\": "src/"}}}"#,
                ),
                (
                    "src/Shape.php",
                    "<?php\nnamespace Acme\\Shapes;\ninterface Shape extends \\JsonSerializable { const SIDES = 0; public function area(): float; }\n",
                ),
                (
                    "src/Named.php",
                    "<?php\nnamespace Acme\\Shapes;\ntrait Named { public string $name = ''; public function label(): string { return $this->name; } }\n",
                ),
                (
                    "src/Circle.php",
                    "<?php\nnamespace Acme\\Shapes;\nfinal readonly class Circle implements Shape { use Named; public function __construct(public float $radius = 1.0) {} public function area(): float { return 3.14 * $this->radius ** 2; } public function jsonSerialize(): mixed { return []; } }\n",
                ),
            ],
        ),
    ];
    for (name, files) in cases {
        let root = scratch(name);
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        check(name, &root, json!({}));
        fs::remove_dir_all(&root).unwrap();
    }
}
