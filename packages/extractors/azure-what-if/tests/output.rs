//! azure-what-if's output, pinned: the extraction (or failure) it writes for each fixture and input, byte for byte, so
//! a change to how it is built can prove its output unchanged.

use projections_extractor_azure_what_if::collect;
use projections_extractor_sdk::testing::{self, Process};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const RG: &str = "/subscriptions/4f6c2b1e-9a3d-4c57-8e21-6b0d9f3a7c45/resourceGroups/rg-shop-prod";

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

/// Pins what collecting `root` with `inputs` on `host` writes: the extraction as `<name>.json`, or the failure as
/// `<name>.txt`.
fn pin(name: &str, host: &Process, root: &Path, inputs: Value) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let definition = json!({"id": "azure", "extractor": "azure-what-if", "inputs": inputs});
    let cx = host.context(root, definition).with_files(vec![]);
    match testing::extract(&cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
}

fn check(name: &str, root: &Path, inputs: Value) {
    pin(name, &Process::new(root), root, inputs);
}

#[test]
fn fixtures_are_pinned() {
    let root = fixtures();
    for side in ["base", "head"] {
        check(
            side,
            &root,
            json!({"whatIfJsonPath": format!("{side}/what-if.json"), "templateJsonPath": format!("{side}/main.json")}),
        );
    }
    check("head-alone", &root, json!({"whatIfJsonPath": "head/what-if.json"}));
    check(
        "template-missing",
        &root,
        json!({"whatIfJsonPath": "head/what-if.json", "templateJsonPath": "missing.json"}),
    );
    check("what-if-missing", &root, json!({"whatIfJsonPath": "missing.json"}));
    check(
        "untrusted",
        &root,
        json!({"templateFile": "head/main.bicep", "resourceGroup": "rg-shop-prod"}),
    );
}

#[test]
fn edge_documents_are_pinned() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let write = |name: &str, value: Value| fs::write(root.join(name), value.to_string()).unwrap();
    let site = |name: &str| format!("{RG}/providers/Microsoft.Web/sites/{name}");
    write(
        "failed.json",
        json!({"status": "Failed", "error": {"code": "InvalidTemplate", "message": "Deployment template validation failed"}}),
    );
    write("running.json", json!({"status": "Running", "changes": []}));
    write("array.json", json!([]));
    write(
        "unknown.json",
        json!({"status": "Succeeded", "changes": [{"resourceId": site("app"), "changeType": "Explode"}]}),
    );
    write(
        "twice.json",
        json!({"status": "Succeeded", "changes": [
            {"resourceId": site("app"), "changeType": "NoChange"},
            {"resourceId": site("APP"), "changeType": "NoChange"},
        ]}),
    );
    write(
        "unrecognized.json",
        json!({"status": "Succeeded", "changes": [{"resourceId": "/tenants/x", "changeType": "NoChange"}]}),
    );
    write(
        "rest.json",
        json!({"status": "Succeeded", "properties": {"changes": [
            {"resourceId": site("old"), "changeType": "Delete", "before": {}, "after": null},
            {"resourceId": site("app"), "changeType": "Unsupported", "unsupportedReason": "Nested template", "after": {
                "location": "westeurope",
                "properties": {"serverFarmId": format!("{RG}/providers/Microsoft.Web/serverfarms/plan"),
                    "keyVaultReferenceIdentity": "SystemAssigned", "siteConfig": {"appSettings": [
                        {"name": "Password", "value": "[parameters('password')]"}]}}}},
            {"resourceId": format!("{RG}/providers/Microsoft.Web/serverfarms/plan"), "changeType": "Ignore",
                "before": {"sku": {"name": "P1v3"}, "properties": {"etag": "w"}}},
        ]}}),
    );
    write(
        "bad-template.json",
        json!({"status": "Succeeded", "changes": [{"resourceId": site("app"), "changeType": "Create", "after": {}}]}),
    );
    write("bad-template.template.json", json!({"resources": "none"}));
    write(
        "array-template.template.json",
        json!({"parameters": {"site": {"defaultValue": "app"}}, "resources": [
            {"type": "Microsoft.Web/sites", "name": "[parameters('site')]", "dependsOn": [
                "[resourceId('Microsoft.Web/serverfarms', 'plan')]", "[resourceId('Microsoft.Web/serverfarms', uniqueString('x'))]", 7]},
        ]}),
    );
    fs::write(root.join("not-json.json"), "{").unwrap();
    for name in ["failed", "running", "array", "unknown", "twice", "unrecognized", "rest", "not-json"] {
        check(&format!("document-{name}"), root, json!({"whatIfJsonPath": format!("{name}.json")}));
    }
    check(
        "document-bad-template",
        root,
        json!({"whatIfJsonPath": "bad-template.json", "templateJsonPath": "bad-template.template.json"}),
    );
    check(
        "document-array-template",
        root,
        json!({"whatIfJsonPath": "rest.json", "templateJsonPath": "array-template.template.json"}),
    );
}

#[test]
fn native_mode_is_pinned() {
    let root = fixtures();
    let mut host = Process::new(&root);
    host.trusted = true;
    host.runner = Some(Arc::new(|argv: &[String], _cwd: &Path| {
        let file = match argv.iter().any(|a| a == "what-if") {
            true => "head/what-if.json",
            false => "head/main.json",
        };
        Ok(projections_extractor_sdk::Output {
            stdout: fs::read_to_string(fixtures().join(file)).unwrap(),
            stderr: String::new(),
        })
    }));
    pin(
        "native-bicep",
        &host,
        &root,
        json!({"templateFile": "head/main.bicep", "resourceGroup": "rg-shop-prod", "parameters": ["adminPassword=unused"]}),
    );
    pin(
        "native-arm",
        &host,
        &root,
        json!({"templateFile": "head/main.json", "scope": "sub", "location": "westeurope"}),
    );
    pin(
        "native-scope-missing",
        &host,
        &root,
        json!({"templateFile": "head/main.bicep", "scope": "mg", "location": "westeurope"}),
    );
    pin(
        "native-scope-unknown",
        &host,
        &root,
        json!({"templateFile": "head/main.bicep", "scope": "galaxy"}),
    );
    pin(
        "native-parameter-invalid",
        &host,
        &root,
        json!({"templateFile": "head/main.bicep", "resourceGroup": "rg", "parameters": ["@secrets"]}),
    );
    pin("native-template-unset", &host, &root, json!({}));
    pin(
        "template-file-missing",
        &host,
        &root,
        json!({"templateFile": "missing.bicep", "resourceGroup": "rg"}),
    );
}
