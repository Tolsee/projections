use super::*;

/// The built-in's composition.
fn collect(cx: &Context) -> Result<Value> {
    crate::extract(cx, defaults())
}
use projections_extractor_sdk::testing::{self, golden};
use projections_extractor_sdk::{normalize_extraction, repository_files};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../php-public-api/tests/fixtures")
        .canonicalize()
        .unwrap()
}

fn context(root: &Path, inputs: Value) -> Context {
    let definition = json!({"id": "api", "extractor": EXTRACTOR, "inputs": inputs});
    testing::context(root, definition).with_files(repository_files(root).unwrap())
}

fn extract(root: &Path, inputs: Value) -> Result<Value> {
    testing::extract(&context(root, inputs), collect)
}

fn ledgerkit(revision: &str) -> Value {
    extract(&fixtures().join("ledgerkit").join(revision), json!({})).unwrap()
}

fn entity<'a>(extraction: &'a Value, id: &str) -> &'a Value {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("no entity {id}"))
}

fn ids(extraction: &Value) -> Vec<&str> {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["id"].as_str().unwrap())
        .collect()
}

fn signature<'a>(extraction: &'a Value, id: &str) -> &'a str {
    entity(extraction, id)["data"]["signature"].as_str().unwrap()
}

/// The api renderer's PHP scenario is these two revisions of the package, as the runner normalizes them.
#[test]
fn the_api_renderer_scenario_is_this_extractors_output() {
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../renderers/api/fixtures");
    for (revision, name) in [("v1", "php-before.json"), ("v2", "php-after.json")] {
        let extraction = normalize_extraction(&ledgerkit(revision)).unwrap();
        golden(&renderer.join(name), &extraction);
    }
}

#[test]
fn the_autoloaded_public_declarations_are_read_and_internal_private_and_test_ones_are_not() {
    let extraction = ledgerkit("v1");
    assert_eq!(extraction["presence"], "present");
    assert_eq!(extraction["metadata"]["package"], "acme/ledgerkit");
    assert_eq!(extraction["metadata"]["sources"], json!(["src"]));
    let ids = ids(&extraction);
    for id in [
        "php:Acme\\Ledger\\",
        "php:Acme\\Ledger\\Formats\\",
        "php:Acme\\Ledger\\Ledger",
        "php:Acme\\Ledger\\Ledger::post()",
        "php:Acme\\Ledger\\Ledger::$entries",
        "php:Acme\\Ledger\\Ledger::ROUNDING",
        "php:Acme\\Ledger\\Concerns\\HasMemo::$memo",
        "php:Acme\\Ledger\\open_ledger()",
        "php:const Acme\\Ledger\\VERSION",
        "php:ledger()",
    ] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    // Private members, @internal declarations, autoload-dev's tests and a final class's protected members aren't API.
    for absent in [
        "php:Acme\\Ledger\\Ledger::checksum()",
        "php:Acme\\Ledger\\Ledger::SALT",
        "php:Acme\\Ledger\\Ledger::rows()",
        "php:Acme\\Ledger\\Internal\\Checksum",
        "php:Acme\\Ledger\\Internal\\",
        "php:Acme\\Ledger\\Tests\\LedgerTest",
        "php:Acme\\Ledger\\Entry::cents()",
        "php:Acme\\Ledger\\Formats\\CsvWriter::$separator",
    ] {
        assert!(!ids.contains(&absent), "{absent} in {ids:?}");
    }
    // Each declaration is labeled as PHP spells it; a namespace's EXTRACTOR ends in `\`, and the global namespace has none.
    assert_eq!(
        entity(&extraction, "php:Acme\\Ledger\\Entry::$amount")["label"],
        "Acme\\Ledger\\Entry::$amount"
    );
    assert_eq!(entity(&extraction, "php:Acme\\Ledger\\")["label"], "Acme\\Ledger");
    assert_eq!(entity(&extraction, "php:ledger()")["label"], "ledger()");
    assert!(
        !extraction["relationships"]
            .as_array()
            .unwrap()
            .iter()
            .any(|relationship| relationship["to"] == "php:ledger()")
    );
    assert_eq!(
        entity(&extraction, "php:Acme\\Ledger\\Ledger")["evidence"][0],
        json!({"kind": "source", "source": "src/Ledger.php", "location": {"line": 17}})
    );
    let contains =
        extraction["relationships"].as_array().unwrap().iter().any(|relationship| {
            relationship["from"] == "php:Acme\\Ledger\\Ledger" && relationship["to"] == "php:Acme\\Ledger\\Ledger::post()"
        });
    assert!(contains);
}

#[test]
fn signatures_write_every_kind_of_declaration() {
    let v1 = ledgerkit("v1");
    let v2 = ledgerkit("v2");
    let cases = [
        (
            &v1,
            "php:Acme\\Ledger\\Ledger",
            "class Ledger implements Countable, IteratorAggregate\n    use HasMemo;",
        ),
        (&v1, "php:Acme\\Ledger\\Entry", "final readonly class Entry"),
        (&v1, "php:Acme\\Ledger\\Kind", "enum Kind: string implements HasLabel"),
        (&v1, "php:Acme\\Ledger\\Kind::Credit", "case Credit = 'credit'"),
        (&v1, "php:Acme\\Ledger\\Kind::DEFAULT", "public const DEFAULT = self::Credit"),
        (&v1, "php:Acme\\Ledger\\Store", "interface Store extends \\Countable"),
        (
            &v1,
            "php:Acme\\Ledger\\Store::load()",
            "public function load(string $name): ?Ledger",
        ),
        (&v1, "php:Acme\\Ledger\\Concerns\\HasMemo", "trait HasMemo"),
        (
            &v1,
            "php:Acme\\Ledger\\Concerns\\HasMemo::count()",
            "abstract public function count(): int",
        ),
        (&v1, "php:Acme\\Ledger\\Formats\\Writer", "abstract class Writer"),
        (
            &v1,
            "php:Acme\\Ledger\\Formats\\Writer::write()",
            "abstract public function write(Ledger $ledger, $stream): int",
        ),
        (
            &v1,
            "php:Acme\\Ledger\\Ledger::open()",
            "public static function open(string $name, Kind ...$kinds): static",
        ),
        (
            &v1,
            "php:Acme\\Ledger\\Ledger::totals()",
            "public function &totals(array &$into = []): array",
        ),
        (&v1, "php:Acme\\Ledger\\Ledger::$default", "public static ?self $default = null"),
        (&v1, "php:Acme\\Ledger\\Ledger::$name", "public readonly string $name"),
        (&v1, "php:Acme\\Ledger\\Ledger::$kind", "protected Kind $kind"),
        (
            &v1,
            "php:Acme\\Ledger\\Ledger::__construct()",
            "public function __construct(public readonly string $name, protected Kind $kind = Kind::Credit)",
        ),
        (&v1, "php:Acme\\Ledger\\Entry::$amount", "public int $amount"),
        (
            &v1,
            "php:Acme\\Ledger\\Ledger::ROUNDING",
            "final protected const ROUNDING = PHP_ROUND_HALF_UP",
        ),
        (
            &v2,
            "php:Acme\\Ledger\\Ledger::ROUNDING",
            "final protected const int ROUNDING = PHP_ROUND_HALF_UP",
        ),
        (&v2, "php:Acme\\Ledger\\Ledger::$version", "public private(set) int $version = 1"),
        (
            &v2,
            "php:Acme\\Ledger\\Ledger::balance()",
            "protected function balance(?Kind $kind = null, (Countable&Traversable)|null $only = null): int",
        ),
        (&v1, "php:const Acme\\Ledger\\VERSION", "const VERSION = '1.0'"),
        (&v1, "php:Acme\\Ledger\\open_ledger()", "function open_ledger(string $name): Ledger"),
        (&v1, "php:ledger()", "function ledger(): Ledger"),
        (
            &v2,
            "php:Acme\\Ledger\\Formats\\JsonWriter::__construct()",
            "public function __construct(public int $flags = JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR)",
        ),
    ];
    for (extraction, id, expected) in cases {
        assert_eq!(signature(extraction, id), expected, "{id}");
    }
}

#[test]
fn contracts_record_the_facts_compatibility_rules_read() {
    let v2 = ledgerkit("v2");
    let open = &entity(&v2, "php:Acme\\Ledger\\Ledger::open()")["data"];
    assert_eq!(open["contract"]["static"], true);
    assert_eq!(
        open["contract"]["attributes"],
        json!(["#[\\Deprecated('Open ledgers with the helper function instead', since: '2.0')]"])
    );
    // Why it is deprecated, in words: the attribute's message, or the doc comment's `@deprecated` text.
    assert_eq!(open["deprecated"], "Open ledgers with the helper function instead");
    let parameters = &open["contract"]["signatures"][0]["parameters"];
    assert_eq!(
        parameters[1],
        json!({"name": "kinds", "type": {"text": "Kind"}, "optional": true, "variadic": true, "passing": "value"})
    );
    let with_note = &entity(&v2, "php:Acme\\Ledger\\Entry::withNote()")["data"];
    assert_eq!(with_note["deprecated"], "Use a new Entry with the note instead.");
    let totals = &entity(&v2, "php:Acme\\Ledger\\Ledger::totals()")["data"]["contract"]["signatures"][0]["parameters"][0];
    assert_eq!((&totals["passing"], &totals["default"]), (&json!("ref"), &json!("[]")));
    let entry = &entity(&v2, "php:Acme\\Ledger\\Entry")["data"]["contract"];
    assert_eq!((&entry["sealed"], &entry["native"]["readonly"]), (&json!(true), &json!(true)));
    let amount = &entity(&v2, "php:Acme\\Ledger\\Entry::$amount")["data"]["contract"];
    assert_eq!(amount["readonly"], true);
    assert_eq!(amount["access"], json!({"read": "public"}));
    assert_eq!(amount["native"]["promoted"], true);
    let version = &entity(&v2, "php:Acme\\Ledger\\Ledger::$version")["data"]["contract"];
    assert_eq!(version["access"], json!({"read": "public"}));
    let kind = &entity(&v2, "php:Acme\\Ledger\\Kind")["data"]["contract"];
    assert_eq!((&kind["underlying"], &kind["sealed"]), (&json!("string"), &json!(true)));
    assert_eq!(kind["supertypes"], json!([{"relation": "implements", "type": "HasLabel"}]));
    let store_load = &entity(&v2, "php:Acme\\Ledger\\Store::load()")["data"]["contract"];
    assert_eq!(store_load["abstract"], true);
    let ledger = &entity(&v2, "php:Acme\\Ledger\\Ledger")["data"]["contract"];
    assert_eq!(ledger["native"], json!({"api": true, "traits": ["HasMemo"]}));
    let constructor = &entity(&v2, "php:Acme\\Ledger\\Ledger::__construct()")["data"]["contract"];
    assert_eq!(
        (&constructor["declaration"], &constructor["signatures"][0]["returns"]["text"]),
        (&json!("constructor"), &json!("void"))
    );
}

/// A value is written whole however long, so a change anywhere in it shows (the lesson of python-public-api's #840).
#[test]
fn long_values_are_written_whole() {
    let id = "php:Acme\\Ledger\\Ledger::CURRENCIES";
    let v2 = ledgerkit("v2");
    let value = entity(&v2, id)["data"]["contract"]["value"].as_str().unwrap().to_owned();
    assert!(value.len() > 100, "{value}");
    assert!(value.ends_with("'CHF' => 'Swiss franc']"), "{value}");
    assert_eq!(signature(&v2, id), format!("public const CURRENCIES = {value}"));
}

/// The breaking changes between the revisions show as changed or removed declarations, and the compatible ones as
/// additions.
#[test]
fn a_release_shows_its_breaking_and_compatible_changes() {
    let (v1, v2) = (ledgerkit("v1"), ledgerkit("v2"));
    // Breaking: a required parameter, a nullable return, a removed method and an interface method implementers lack.
    assert_eq!(
        signature(&v1, "php:Acme\\Ledger\\Ledger::post()"),
        "public function post(Entry $entry): void"
    );
    assert_eq!(
        signature(&v2, "php:Acme\\Ledger\\Ledger::post()"),
        "public function post(Entry $entry, bool $strict): void"
    );
    assert_eq!(
        signature(&v2, "php:Acme\\Ledger\\Ledger::find()"),
        "public function find(int|string $id): ?Entry"
    );
    assert!(ids(&v1).contains(&"php:Acme\\Ledger\\Ledger::merge()"));
    assert!(!ids(&v2).contains(&"php:Acme\\Ledger\\Ledger::merge()"));
    assert!(!ids(&v1).contains(&"php:Acme\\Ledger\\Store::delete()"));
    // Compatible: an optional parameter, a new method, an enum case, a promoted property and a class.
    assert_eq!(
        signature(&v2, "php:Acme\\Ledger\\open_ledger()"),
        "function open_ledger(string $name, Kind $kind = Kind::Credit): Ledger"
    );
    for added in [
        "php:Acme\\Ledger\\Ledger::reverse()",
        "php:Acme\\Ledger\\Kind::Transfer",
        "php:Acme\\Ledger\\Formats\\JsonWriter",
        "php:Acme\\Ledger\\Entry::$memo",
    ] {
        assert!(!ids(&v1).contains(&added) && ids(&v2).contains(&added), "{added}");
    }
    // A final class's protected method is no one else's to call.
    assert!(!ids(&v2).contains(&"php:Acme\\Ledger\\Formats\\JsonWriter::header()"));
}

#[test]
fn namespaces_scope_the_api() {
    let extraction = extract(&fixtures().join("ledgerkit/v1"), json!({"namespaces": ["Acme\\Ledger\\Formats"]})).unwrap();
    let ids = ids(&extraction);
    assert!(ids.contains(&"php:Acme\\Ledger\\Formats\\Writer"));
    assert!(ids.iter().all(|id| id.contains("Formats")), "{ids:?}");
    let error = extract(&fixtures().join("ledgerkit/v1"), json!({"namespaces": ["Acme Ledger"]})).unwrap_err();
    assert!(error.to_string().contains("inputs.namespaces"), "{error}");
}

#[test]
fn an_unreadable_file_is_reported_unresolved_and_the_rest_is_read() {
    let cx = context(&fixtures().join("broken"), json!({}));
    let extraction = testing::extract(&cx, collect).unwrap();
    assert!(ids(&extraction).contains(&"php:Broken\\Good::ok()"));
    assert!(!ids(&extraction).iter().any(|id| id.contains("Bad")));
    assert_eq!(
        extraction["metadata"]["unresolved"],
        json!([{"source": "src/Bad.php", "line": 9, "reason": "a string is never closed"}])
    );
    let warnings = cx.warnings();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].to_string().contains("src/Bad.php can't be read"), "{}", warnings[0]);
}

#[test]
fn a_revision_without_composer_json_has_an_absent_api() {
    let root = fixtures().join("ledgerkit/v1/src");
    let extraction = extract(&root, json!({})).unwrap();
    assert_eq!(extraction["presence"], "absent");
    assert_eq!(extraction["entities"], json!([]));
}

#[test]
fn a_package_in_a_subdirectory_is_read_with_its_root() {
    let extraction = extract(&fixtures(), json!({"root": "ledgerkit/v2"})).unwrap();
    assert_eq!(
        entity(&extraction, "php:Acme\\Ledger\\Ledger")["evidence"][0]["source"],
        "ledgerkit/v2/src/Ledger.php"
    );
}

#[test]
fn constants_promotions_encodings_and_switches_keep_their_declarations() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("composer.json"), r#"{"autoload": {"classmap": ["src/"]}}"#).unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    let source = "<?php\nnamespace Acme;\n\nconst Status = 1;\nclass Status {}\n\nfinal class Money\n{\n    private function __construct(public readonly int $cents, protected int $scale = 2) {}\n}\n\nswitch (PHP_OS_FAMILY) {\n    case 'Windows':\n    default:\n        function helper(): void {}\n        break;\n}\n";
    std::fs::write(root.path().join("src/Acme.php"), source).unwrap();
    // A Latin-1 comment isn't UTF-8.
    std::fs::write(
        root.path().join("src/Legacy.php"),
        b"<?php\n// Caf\xe9\nfunction legacy(): void {}\n",
    )
    .unwrap();
    let cx = context(root.path(), json!({}));
    let extraction = testing::extract(&cx, collect).unwrap();
    let found = ids(&extraction);
    for id in [
        "php:const Acme\\Status",
        "php:Acme\\Status",
        "php:Acme\\Money::$cents",
        "php:Acme\\helper()",
        "php:legacy()",
    ] {
        assert!(found.contains(&id), "{id} in {found:?}");
    }
    assert_eq!(entity(&extraction, "php:const Acme\\Status")["label"], "Acme\\Status");
    // The constructor is private, and the final class's protected property isn't API.
    assert!(
        !found.contains(&"php:Acme\\Money::__construct()") && !found.contains(&"php:Acme\\Money::$scale"),
        "{found:?}"
    );
    assert!(cx.diagnostics().is_empty(), "{}", cx.diagnostics());
}
