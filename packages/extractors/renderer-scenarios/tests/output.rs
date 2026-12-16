//! renderer-scenarios' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged. The fixtures are synthetic
//! copies, never the repository's own scenarios, which change often.

use projections_extractor_renderer_scenarios::collect;
use projections_extractor_sdk::{ComparisonRequest, Context, repository_files, testing};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The largest document or extraction file it reads, in bytes (docs/contracts/scenarios.md).
const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
/// The largest comparator file it reads, in bytes.
const MAX_COMPARATOR_BYTES: u64 = 16 * 1024 * 1024;
/// The most scenarios a document lists.
const MAX_SCENARIOS: usize = 1000;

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

/// The comparison service the `projections` CLI provides, stood in for so the goldens pin only what this extractor
/// does: the comparison names the comparator file it was given (and its size) and the options, and its changes are
/// `options.changes` when given, else each entity added, removed or unchanged by ID. `options.fail` fails it with that
/// message, as a comparator that fails does.
fn compare(request: &ComparisonRequest<'_>) -> anyhow::Result<Value> {
    if let Some(message) = request.options.get("fail") {
        anyhow::bail!("the comparator failed: {message}");
    }
    let changes = match request.options.get("changes") {
        Some(changes) => changes.clone(),
        None => changes_by_id(request.before, request.after),
    };
    let comparator = match request.file {
        Some((path, rules)) => json!({"file": path, "bytes": rules.len()}),
        None => json!("default"),
    };
    Ok(json!({"protocolVersion": 0, "comparator": comparator, "options": request.options, "steps": [], "changes": changes}))
}

/// Each entity of `before` and `after`, by ID: added, removed or unchanged.
fn changes_by_id(before: &Value, after: &Value) -> Value {
    let ids = |extraction: &Value| -> BTreeSet<String> {
        extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (before, after) = (ids(before), ids(after));
    let changes: Vec<Value> = before
        .union(&after)
        .map(|id| {
            let sides = |side: &BTreeSet<String>| if side.contains(id) { json!([id]) } else { json!([]) };
            let status = match (before.contains(id), after.contains(id)) {
                (true, false) => "removed",
                (false, true) => "added",
                _ => "unchanged",
            };
            json!({"id": id, "collection": "entities", "status": status, "correspondence": "exact",
                "before": sides(&before), "after": sides(&after), "varied": []})
        })
        .collect();
    Value::Array(changes)
}

/// The failure as it's reported, the same on every platform: the checkout's directory as `<root>`, with `/`
/// separators after it, and an operating system's error as its kind. On Windows the canonical root is an extended
/// path (`\\?\C:\...`), which a message may print without its `\\?\` prefix, so both forms are the root.
fn failure(error: &anyhow::Error, root: &Path) -> String {
    let canonical = root.display().to_string();
    let plain = canonical.strip_prefix(EXTENDED_PATH).unwrap_or(&canonical).to_owned();
    let causes: Vec<String> = error
        .chain()
        .map(|cause| match cause.downcast_ref::<std::io::Error>() {
            Some(io) => format!("{:?}", io.kind()),
            None => {
                let text = cause.to_string();
                let rooted = text.contains(&canonical) || text.contains(&plain);
                match rooted {
                    true => text.replace(&canonical, "<root>").replace(&plain, "<root>").replace('\\', "/"),
                    false => text,
                }
            }
        })
        .collect();
    format!("{}\n", causes.join(": "))
}

/// The prefix of a Windows extended-length path, which canonical paths there carry.
const EXTENDED_PATH: &str = r"\\?\";

/// The context a runner gives it for `root`'s project `project` (`""` for the root) with `inputs`, its comparisons
/// computed by [`compare`].
fn context(root: &Path, project: &str, inputs: Value) -> Context {
    let mut request = testing::request(
        root,
        json!({"id": "gallery", "extractor": "renderer-scenarios", "renderer": "gallery", "inputs": inputs}),
        false,
    );
    if !project.is_empty() {
        request["repository"]["project"] = json!(project);
    }
    Context::new("renderer-scenarios", request)
        .unwrap()
        .with_files(repository_files(root).unwrap())
        .with_comparisons(compare)
}

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`),
/// and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value) {
    let root = root.canonicalize().unwrap();
    pin(name, &root, &context(&root, "", inputs));
}

/// [`check`] for the context `cx` examining `root`, canonical.
fn pin(name: &str, root: &Path, cx: &Context) {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens");
    fs::create_dir_all(&goldens).unwrap();
    match testing::extract(cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &failure(&error, root)),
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

/// A file of `size` bytes, written sparse so a size limit is cheap to pass.
fn sized(root: &Path, path: &str, size: u64) {
    write(root, path, "");
    fs::OpenOptions::new()
        .write(true)
        .open(root.join(path))
        .unwrap()
        .set_len(size)
        .unwrap();
}

/// A `graph/v0` extraction of a service entity for each ID, in the order given.
fn graph(ids: &[&str]) -> Value {
    json!({"protocolVersion": 0, "schema": "graph/v0",
        "entities": ids.iter().map(|id| json!({"id": id, "kind": "service", "label": id.to_uppercase()})).collect::<Vec<_>>(),
        "relationships": []})
}

/// A `projections.scenarios` document for the `graph` renderer listing `scenarios`.
fn document(scenarios: Value) -> String {
    json!({"format": "projections.scenarios", "version": 0, "renderer": "graph", "scenarios": scenarios}).to_string()
}

/// The fixtures beside `a/scenarios.json` that its scenarios name.
fn fixtures(root: &Path) {
    write(root, "a/before.json", graph(&["orders", "billing"]).to_string());
    write(root, "a/after.json", graph(&["orders", "payments"]).to_string());
    write(root, "a/x.comparator.yaml", "format: projections.comparator\n");
}

/// Pins a revision whose only document, `a/scenarios.json`, lists the one scenario `scenario`, beside [`fixtures`].
fn one(name: &str, scenario: Value) {
    let root = tempfile::tempdir().unwrap();
    fixtures(root.path());
    write(root.path(), "a/scenarios.json", document(json!([scenario])));
    check(name, root.path(), json!({}));
}

/// Pins a revision whose only document is `a/scenarios.json`, holding `text`.
fn only(name: &str, text: impl AsRef<[u8]>) {
    let root = tempfile::tempdir().unwrap();
    fixtures(root.path());
    write(root.path(), "a/scenarios.json", text);
    check(name, root.path(), json!({}));
}

/// The documents the extractor's own tests read: a titled document for the `graph` renderer with a comparison, one
/// by a comparator file with options, and an extraction; an untitled one with custom bundles, built and not; and a
/// file of another format.
fn documents(root: &Path) {
    let graph_scenarios = json!({
        "format": "projections.scenarios", "version": 0, "title": "Graph", "renderer": "graph",
        "scenarios": [
            {"id": "platform", "title": "Service platform", "description": "Payments split out.",
             "before": "fixtures/before.json", "after": "fixtures/after.json"},
            {"id": "priority", "title": "Payments first", "group": "Custom order",
             "before": "fixtures/before.json", "after": "fixtures/saved.json",
             "comparator": {"file": "../comparators/priority.comparator.yaml", "options": {"priority": ["payments"]}},
             "presentation": {"mode": "side-by-side"}},
            {"id": "snapshot", "title": "One revision", "extraction": graph(&["api"])}
        ]
    });
    let custom = json!({
        "format": "projections.scenarios", "version": 0,
        "scenarios": [
            {"id": "named", "title": "Named bundle", "renderer": {"bundle": "dist"}, "extraction": graph(&["a"])},
            {"id": "unbuilt", "title": "Unbuilt bundle", "renderer": {"bundle": "missing"}, "extraction": graph(&["a"])}
        ]
    });
    write(root, "renderers/graph/scenarios.json", graph_scenarios.to_string());
    write(
        root,
        "renderers/graph/fixtures/before.json",
        graph(&["orders", "billing"]).to_string(),
    );
    write(
        root,
        "renderers/graph/fixtures/after.json",
        graph(&["orders", "payments"]).to_string(),
    );
    write(
        root,
        "renderers/graph/fixtures/saved.json",
        json!({"format": "projections.extraction", "extraction": graph(&["payments", "orders"])}).to_string(),
    );
    write(
        root,
        "renderers/comparators/priority.comparator.yaml",
        "format: projections.comparator\n",
    );
    write(root, "renderers/custom/scenarios.json", custom.to_string());
    write(
        root,
        "renderers/custom/dist/renderer.json",
        json!({"format": "projections.renderer", "version": 0, "name": "cards", "title": "Cards", "handles": []}).to_string(),
    );
    write(
        root,
        "renderers/other/scenarios.json",
        json!({"format": "something-else"}).to_string(),
    );
}

#[test]
fn every_document_and_input_writes_its_golden_output() {
    let root = tempfile::tempdir().unwrap();
    documents(root.path());
    check("documents", root.path(), json!({}));
    check("include-empty", root.path(), json!({"include": []}));
    check(
        "include-and-exclude",
        root.path(),
        json!({"include": ["renderers/**/scenarios.json"], "exclude": ["renderers/graph/**"]}),
    );
    check(
        "include-several",
        root.path(),
        json!({"include": ["renderers/custom/scenarios.json", "renderers/other/*.json"]}),
    );
    check(
        "include-matches-nothing",
        root.path(),
        json!({"include": ["docs/**/scenarios.json"]}),
    );
    check("exclude-everything", root.path(), json!({"exclude": ["**"]}));
    check("include-not-array", root.path(), json!({"include": "**/scenarios.json"}));
    check("include-null", root.path(), json!({"include": null}));
    check("include-entry-not-text", root.path(), json!({"include": [7]}));
    check("include-entry-empty", root.path(), json!({"include": [""]}));
    check("exclude-not-array", root.path(), json!({"exclude": {}}));
    check("exclude-entry-not-text", root.path(), json!({"exclude": [true]}));
    check("first-invalid-input-fails", root.path(), json!({"include": 1, "exclude": 2}));

    // Without the comparison service, a comparison can't be made.
    let canonical = root.path().canonicalize().unwrap();
    let cx = testing::context(
        &canonical,
        json!({"id": "gallery", "extractor": "renderer-scenarios", "renderer": "gallery"}),
    );
    pin("without-comparisons", &canonical, &cx);

    // Its project is a directory of the repository: what it names is repository-relative.
    let nested = tempfile::tempdir().unwrap();
    documents(&nested.path().join("site"));
    write(nested.path(), "outside/scenarios.json", document(json!([])));
    let canonical = nested.path().canonicalize().unwrap();
    pin("nested-project", &canonical, &context(&canonical, "site", json!({})));

    let empty = tempfile::tempdir().unwrap();
    check("empty-revision", empty.path(), json!({}));
}

#[test]
fn every_document_edge_writes_its_golden_output() {
    only("document-not-utf8", [0xff, 0xfe, b'{', b'}']);
    only("document-not-json", "{\"format\": ");
    only("document-with-bom", format!("\u{feff}{}", document(json!([]))));
    only("document-json-array", "[]");
    only("document-without-format", json!({"version": 0, "scenarios": []}).to_string());
    only(
        "version-unsupported",
        json!({"format": "projections.scenarios", "version": 1, "scenarios": []}).to_string(),
    );
    only(
        "version-missing",
        json!({"format": "projections.scenarios", "scenarios": []}).to_string(),
    );
    only(
        "document-unknown-field",
        json!({"format": "projections.scenarios", "version": 0, "scenarios": [], "owner": "me"}).to_string(),
    );
    only(
        "document-title-empty",
        json!({"format": "projections.scenarios", "version": 0, "title": " ", "scenarios": []}).to_string(),
    );
    only(
        "document-title-not-text",
        json!({"format": "projections.scenarios", "version": 0, "title": 3, "scenarios": []}).to_string(),
    );
    only(
        "scenarios-missing",
        json!({"format": "projections.scenarios", "version": 0}).to_string(),
    );
    only(
        "scenarios-not-array",
        json!({"format": "projections.scenarios", "version": 0, "scenarios": {}}).to_string(),
    );
    only(
        "scenarios-empty",
        json!({"format": "projections.scenarios", "version": 0, "title": "Nothing yet", "scenarios": []}).to_string(),
    );
    let too_many: Vec<Value> = (0..=MAX_SCENARIOS)
        .map(|index| json!({"id": format!("s{index}"), "title": "S", "extraction": graph(&[])}))
        .collect();
    only("scenarios-too-many", document(Value::Array(too_many)));
    only(
        "document-renderer-invalid",
        json!({"format": "projections.scenarios", "version": 0, "renderer": "", "scenarios": []}).to_string(),
    );
    only(
        "document-without-renderer",
        json!({"format": "projections.scenarios", "version": 0,
            "scenarios": [{"id": "a", "title": "A", "renderer": "text-diff", "extraction": graph(&["a"])}]})
        .to_string(),
    );

    // A document's default renderer can be a bundle; its scenarios name it, and may name another.
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "a/scenarios.json",
        json!({"format": "projections.scenarios", "version": 0, "title": "Cards", "renderer": {"bundle": "dist"},
        "scenarios": [
            {"id": "default", "title": "Default", "extraction": graph(&["a"])},
            {"id": "graph", "title": "Graph", "renderer": "graph", "extraction": graph(&["a"])}
        ]})
        .to_string(),
    );
    write(
        root.path(),
        "a/dist/renderer.json",
        json!({"format": "projections.renderer", "version": 0, "name": "cards"}).to_string(),
    );
    check("document-renderer-bundle", root.path(), json!({}));

    // Documents are read in path order, and their paths are escaped in IDs.
    let root = tempfile::tempdir().unwrap();
    for path in [
        "z/scenarios.json",
        "my graph/scenarios.json",
        "a%b/scenarios.json",
        "scenarios.json",
    ] {
        write(
            root.path(),
            path,
            document(json!([{"id": "only", "title": "Only", "extraction": graph(&["a"])}])),
        );
    }
    check("document-paths", root.path(), json!({}));

    let root = tempfile::tempdir().unwrap();
    sized(root.path(), "a/scenarios.json", MAX_DOCUMENT_BYTES + 1);
    check("document-too-large", root.path(), json!({}));

    #[cfg(unix)]
    {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), "real/scenarios.json", document(json!([])));
        std::os::unix::fs::symlink("../real/scenarios.json", {
            fs::create_dir_all(root.path().join("a")).unwrap();
            root.path().join("a/scenarios.json")
        })
        .unwrap();
        check("document-symlink", root.path(), json!({"include": ["a/scenarios.json"]}));
    }
}

#[test]
fn every_scenario_edge_writes_its_golden_output() {
    let extraction = graph(&["a"]);

    // The extractor's own invalid scenarios.
    one(
        "scenario-unknown-field",
        json!({"id": "a", "title": "A", "extraction": extraction, "extra": 1}),
    );
    one(
        "before-leaves-project",
        json!({"id": "a", "title": "A", "before": "../../../outside.json", "after": "x.json"}),
    );
    one(
        "before-absolute",
        json!({"id": "a", "title": "A", "before": "/etc/x.json", "after": "x.json"}),
    );
    one(
        "comparator-without-before",
        json!({"id": "a", "title": "A", "extraction": extraction, "comparator": "x.comparator.yaml"}),
    );
    one(
        "extraction-invalid",
        json!({"id": "a", "title": "A", "extraction": {"protocolVersion": 0}}),
    );
    one("id-not-filename-safe", json!({"id": "a b", "title": "A", "extraction": extraction}));
    one(
        "renderer-not-a-name",
        json!({"id": "a", "title": "A", "renderer": "../graph", "extraction": extraction}),
    );

    // Its ID and title.
    one("scenario-not-object", json!("a"));
    one("id-missing", json!({"title": "A", "extraction": extraction}));
    one("id-empty", json!({"id": "", "title": "A", "extraction": extraction}));
    one("id-not-text", json!({"id": 1, "title": "A", "extraction": extraction}));
    only(
        "id-duplicate",
        document(json!([
            {"id": "a", "title": "A", "extraction": extraction},
            {"id": "a", "title": "Again", "extraction": extraction}
        ])),
    );
    one("title-missing", json!({"id": "a", "extraction": extraction}));
    one("title-blank", json!({"id": "a", "title": "  ", "extraction": extraction}));

    // Its renderer.
    let identifiers: Vec<Value> = ["Graph.Custom", "my_renderer", "0-graph", &"r".repeat(100)]
        .iter()
        .enumerate()
        .map(|(index, name)| json!({"id": format!("r{index}"), "title": name, "renderer": name, "extraction": extraction}))
        .collect();
    only("renderer-identifiers", document(Value::Array(identifiers)));
    one(
        "renderer-too-long",
        json!({"id": "a", "title": "A", "renderer": "r".repeat(101), "extraction": extraction}),
    );
    one(
        "renderer-starts-with-dot",
        json!({"id": "a", "title": "A", "renderer": ".graph", "extraction": extraction}),
    );
    one(
        "renderer-not-text",
        json!({"id": "a", "title": "A", "renderer": 1, "extraction": extraction}),
    );
    one(
        "renderer-object-without-bundle",
        json!({"id": "a", "title": "A", "renderer": {"name": "graph"}, "extraction": extraction}),
    );
    one(
        "renderer-bundle-and-more",
        json!({"id": "a", "title": "A", "renderer": {"bundle": "dist", "name": "graph"}, "extraction": extraction}),
    );
    one(
        "renderer-bundle-absolute",
        json!({"id": "a", "title": "A", "renderer": {"bundle": "/dist"}, "extraction": extraction}),
    );
    only(
        "renderer-bundle-project",
        json!({"format": "projections.scenarios", "version": 0,
            "scenarios": [{"id": "a", "title": "A", "renderer": {"bundle": ".."}, "extraction": extraction}]})
        .to_string(),
    );
    let root = tempfile::tempdir().unwrap();
    let bundles = [
        ("named", "dist", Some(json!({"name": "cards"}))),
        ("shared", "../shared/dist", Some(json!({"name": "shared-cards"}))),
        ("here", ".", Some(json!({"name": "here"}))),
        ("uppercase", "upper", Some(json!({"name": "Cards"}))),
        ("long", "long", Some(json!({"name": "c".repeat(65)}))),
        ("longest", "longest", Some(json!({"name": "c".repeat(64)}))),
        ("unnamed", "unnamed", Some(json!({"title": "Cards"}))),
        ("name-not-text", "numbered", Some(json!({"name": 7}))),
        ("unbuilt", "missing", None),
    ];
    let scenarios: Vec<Value> = bundles
        .iter()
        .map(|(id, bundle, _)| json!({"id": id, "title": id, "renderer": {"bundle": bundle}, "extraction": extraction}))
        .collect();
    write(root.path(), "a/scenarios.json", document(Value::Array(scenarios)));
    for (_, bundle, manifest) in &bundles {
        if let Some(manifest) = manifest {
            let directory = bundle.strip_prefix("../").unwrap_or(&format!("a/{bundle}")).to_owned();
            write(root.path(), &format!("{directory}/renderer.json"), manifest.to_string());
        }
    }
    check("renderer-bundles", root.path(), json!({}));
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "a/dist/renderer.json", "{");
    write(
        root.path(),
        "a/scenarios.json",
        document(json!([{"id": "a", "title": "A", "renderer": {"bundle": "dist"}, "extraction": extraction}])),
    );
    check("renderer-manifest-not-json", root.path(), json!({}));
    only(
        "renderer-missing",
        json!({"format": "projections.scenarios", "version": 0,
            "scenarios": [{"id": "a", "title": "A", "extraction": extraction}]})
        .to_string(),
    );

    // Its group, description and presentation.
    only(
        "fields",
        json!({"format": "projections.scenarios", "version": 0, "title": "Fields", "renderer": "graph", "scenarios": [
            {"id": "grouped", "title": "Grouped", "group": "Group", "description": "Described.",
             "presentation": {"mode": "side-by-side", "height": 400}, "extraction": extraction},
            {"id": "plain", "title": "Plain", "presentation": {}, "extraction": extraction}
        ]})
        .to_string(),
    );
    one(
        "group-empty",
        json!({"id": "a", "title": "A", "group": "", "extraction": extraction}),
    );
    one(
        "description-not-text",
        json!({"id": "a", "title": "A", "description": ["x"], "extraction": extraction}),
    );
    one(
        "presentation-not-object",
        json!({"id": "a", "title": "A", "presentation": "side-by-side", "extraction": extraction}),
    );

    // Its extraction, or before and after.
    let root = tempfile::tempdir().unwrap();
    fixtures(root.path());
    write(root.path(), "a/raw.json", graph(&["b", "a"]).to_string());
    write(
        root.path(),
        "a/saved.json",
        json!({"format": "projections.extraction", "extraction": graph(&["c"])}).to_string(),
    );
    write(root.path(), "shared/graph.json", graph(&["shared"]).to_string());
    write(
        root.path(),
        "a/scenarios.json",
        document(json!([
            {"id": "inline", "title": "Inline", "extraction": graph(&["z", "y"])},
            {"id": "raw", "title": "Raw", "extraction": "raw.json"},
            {"id": "saved", "title": "Saved", "extraction": "./saved.json"},
            {"id": "shared", "title": "Shared", "extraction": "../shared/graph.json"},
            {"id": "dotted", "title": "Dotted", "before": "./sub/../before.json", "after": "after.json"},
            {"id": "inline-pair", "title": "Inline pair", "before": graph(&["a", "b"]), "after": graph(&["b", "c"])}
        ])),
    );
    check("extractions", root.path(), json!({}));
    one(
        "extraction-and-before",
        json!({"id": "a", "title": "A", "extraction": extraction, "before": "before.json", "after": "after.json"}),
    );
    one(
        "extraction-and-after",
        json!({"id": "a", "title": "A", "extraction": extraction, "after": "after.json"}),
    );
    one("before-only", json!({"id": "a", "title": "A", "before": "before.json"}));
    one("after-only", json!({"id": "a", "title": "A", "after": "after.json"}));
    one("neither", json!({"id": "a", "title": "A"}));
    one(
        "schemas-differ",
        json!({"id": "a", "title": "A", "before": graph(&["a"]),
            "after": {"protocolVersion": 0, "schema": "metrics/v0", "entities": [], "relationships": []}}),
    );
    one(
        "before-invalid",
        json!({"id": "a", "title": "A", "before": {"schema": 1}, "after": "after.json"}),
    );
    one(
        "extraction-file-missing",
        json!({"id": "a", "title": "A", "extraction": "missing.json"}),
    );
    one("extraction-not-path", json!({"id": "a", "title": "A", "extraction": 3}));
    one("extraction-path-empty", json!({"id": "a", "title": "A", "extraction": ""}));
    one(
        "extraction-path-backslash",
        json!({"id": "a", "title": "A", "extraction": "fixtures\\a.json"}),
    );
    one(
        "extraction-path-url",
        json!({"id": "a", "title": "A", "extraction": "https://example.com/a.json"}),
    );
    one("extraction-path-project", json!({"id": "a", "title": "A", "extraction": ".."}));
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "a/binary.json", [0xff, 0xfe]);
    write(root.path(), "a/broken.json", "{\"schema\":");
    write(
        root.path(),
        "a/comparison.json",
        json!({"format": "projections.comparison", "comparison": {}}).to_string(),
    );
    sized(root.path(), "a/huge.json", MAX_DOCUMENT_BYTES + 1);
    for (name, file) in [
        ("extraction-file-not-utf8", "binary.json"),
        ("extraction-file-not-json", "broken.json"),
        ("extraction-file-other-format", "comparison.json"),
        ("extraction-file-too-large", "huge.json"),
    ] {
        write(
            root.path(),
            "a/scenarios.json",
            document(json!([{"id": "a", "title": "A", "extraction": file}])),
        );
        check(name, root.path(), json!({}));
    }

    // Its comparator.
    let root = tempfile::tempdir().unwrap();
    fixtures(root.path());
    for file in [
        "comparator.yaml",
        "comparator.yml",
        "b.comparator.yml",
        "../shared/c.comparator.yaml",
    ] {
        let path = file.strip_prefix("../").unwrap_or(&format!("a/{file}")).to_owned();
        write(root.path(), &path, format!("format: projections.comparator\n# {file}\n"));
    }
    let pair = |id: &str, comparator: Value| json!({"id": id, "title": id, "before": "before.json", "after": "after.json", "comparator": comparator});
    write(
        root.path(),
        "a/scenarios.json",
        document(json!([
            pair("string", json!("x.comparator.yaml")),
            pair("folder", json!("comparator.yaml")),
            pair("yml", json!({"file": "comparator.yml"})),
            pair("named-yml", json!({"file": "b.comparator.yml", "options": {}})),
            pair(
                "shared",
                json!({"file": "../shared/c.comparator.yaml", "options": {"focus": ["orders"]}})
            ),
            pair("options-only", json!({"options": {"focus": ["orders"]}})),
            pair("empty", json!({}))
        ])),
    );
    check("comparators", root.path(), json!({}));
    // A comparison's review counts only its changes to review: a value that varied within tolerance isn't one; a
    // rename is.
    let change = |id: &str, status: &str, correspondence: &str, varied: Value| {
        json!({"id": id, "collection": "entities", "status": status, "correspondence": correspondence,
            "before": [id], "after": [id], "varied": varied})
    };
    let changes = json!([
        change("a", "unchanged", "exact", json!([{"path": "/label"}])),
        change("b", "unchanged", "declared", json!([])),
        change("c", "modified", "exact", json!([])),
    ]);
    one(
        "review",
        json!({"id": "a", "title": "A", "before": graph(&["a", "b", "c"]), "after": graph(&["a", "b", "c"]),
            "comparator": {"options": {"changes": changes}}}),
    );
    one(
        "review-invalid",
        json!({"id": "a", "title": "A", "before": "before.json", "after": "after.json",
            "comparator": {"options": {"changes": [{"id": "a"}]}}}),
    );
    one(
        "comparator-fails",
        json!({"id": "a", "title": "A", "before": "before.json", "after": "after.json",
            "comparator": {"file": "x.comparator.yaml", "options": {"fail": "no rule for services"}}}),
    );
    one(
        "comparator-unknown-field",
        pair("a", json!({"file": "x.comparator.yaml", "rules": []})),
    );
    one("comparator-options-not-object", pair("a", json!({"options": ["focus"]})));
    one("comparator-not-text", pair("a", json!(3)));
    one("comparator-file-not-text", pair("a", json!({"file": 3})));
    one("comparator-not-named", pair("a", json!("rules.yaml")));
    one("comparator-name-without-dot", pair("a", json!("xcomparator.yaml")));
    one("comparator-missing", pair("a", json!("gone.comparator.yaml")));
    one("comparator-leaves-project", pair("a", json!("../../x.comparator.yaml")));
    let root = tempfile::tempdir().unwrap();
    fixtures(root.path());
    sized(root.path(), "a/huge.comparator.yaml", MAX_COMPARATOR_BYTES + 1);
    write(
        root.path(),
        "a/scenarios.json",
        document(json!([pair("a", json!("huge.comparator.yaml"))])),
    );
    check("comparator-too-large", root.path(), json!({}));
}
