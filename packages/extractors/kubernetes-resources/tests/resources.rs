//! The resources a shop's manifests declare at two revisions, and their comparison.
//!
//! `shop/before` and `shop/after` are its manifests before and after a change that renames a Deployment's pod label
//! but not its Service's selector, lets its Role read Secrets, releases a new image and adds a worker. Their
//! extractions are goldens (`PROJECTIONS_UPDATE_GOLDEN=1` rewrites them).

use projections_extractor_kubernetes_resources::collect;
use projections_extractor_sdk::testing::{self, Process, golden};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn listed(root: &Path, directory: &Path, files: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            listed(root, &path, files);
        } else {
            files.push(path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
}

fn extract(root: &Path, inputs: Value) -> anyhow::Result<Value> {
    let mut files = vec![];
    listed(root, root, &mut files);
    files.sort();
    let definition = json!({"id": "cluster", "extractor": "kubernetes-resources", "inputs": inputs});
    let extraction = testing::extract(&Process::new(root).context(root, definition).with_files(files), collect)?;
    projections_engine::normalize(&extraction, "").unwrap();
    Ok(extraction)
}

fn relationship<'a>(extraction: &'a Value, from: &str, to: &str) -> Option<&'a Value> {
    let relationships = extraction["relationships"].as_array().unwrap();
    relationships.iter().find(|edge| edge["from"] == from && edge["to"] == to)
}

fn status<'a>(comparison: &'a Value, id: &str) -> Option<&'a str> {
    let named = |side: &Value| side.as_array().is_some_and(|ids| ids.iter().any(|named| named == id));
    let changes = comparison["changes"].as_array().unwrap();
    let change = changes
        .iter()
        .find(|change| change["collection"] == "entities" && (named(&change["before"]) || named(&change["after"])));
    change.and_then(|change| change["status"].as_str())
}

#[test]
fn a_shops_manifests_are_its_resources_and_their_references() {
    let before = extract(&fixtures().join("shop/before"), json!({})).unwrap();
    let after = extract(&fixtures().join("shop/after"), json!({})).unwrap();
    golden(&fixtures().join("shop/before.expected.json"), &before);
    golden(&fixtures().join("shop/after.expected.json"), &after);

    let (api, service) = ("apps/Deployment:shop/api", "Service:shop/api");
    let ends = [
        ("networking.k8s.io/Ingress:shop/shop", service),
        (service, api),
        (api, "ConfigMap:shop/api-config"),
        (api, "Secret:shop/api-db"),
        (api, "ServiceAccount:shop/api"),
        ("autoscaling/HorizontalPodAutoscaler:shop/api", api),
        (
            "rbac.authorization.k8s.io/RoleBinding:shop/api",
            "rbac.authorization.k8s.io/Role:shop/api",
        ),
        ("rbac.authorization.k8s.io/RoleBinding:shop/api", "ServiceAccount:shop/api"),
        ("Namespace:shop", api),
    ];
    for (from, to) in ends {
        assert!(relationship(&before, from, to).is_some(), "{from} -> {to}");
    }
    assert_eq!(before["metadata"]["unresolvedReferences"], 0);

    // The Service no longer selects the Deployment whose label changed.
    assert!(relationship(&after, service, api).is_none());
    let comparison = projections_comparator_default::compare(&before, &after, &json!({})).unwrap();
    assert_eq!(status(&comparison, api), Some("modified"));
    assert_eq!(status(&comparison, "rbac.authorization.k8s.io/Role:shop/api"), Some("modified"));
    assert_eq!(status(&comparison, "apps/Deployment:shop/worker"), Some("added"));
    assert!(status(&comparison, service).is_none_or(|status| status == "unchanged"));
}

#[test]
fn no_secret_in_a_manifest_is_in_its_extraction() {
    let text = extract(&fixtures().join("shop/before"), json!({})).unwrap().to_string();
    for secret in ["fixture-db-password", "fixture-cache-password"] {
        assert!(!text.contains(secret), "{secret}");
    }
    assert!(text.contains("redis://cache:(sensitive value)@cache.shop:6379"));
}

#[test]
fn rendered_manifests_are_read_instead_of_the_chart() {
    let root = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let object = |name: &str| format!("apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: {name}\n");
    write("chart/Chart.yaml", "apiVersion: v2\nname: app\nversion: 1.0.0\n");
    write("chart/templates/config.yaml", &object("template"));
    write("rendered/prod.yaml", &object("rendered"));
    write("other.yaml", &object("other"));
    let ids = |inputs: Value| -> (Vec<String>, Value) {
        let extraction = extract(root.path(), inputs).unwrap();
        let entities = extraction["entities"].as_array().unwrap();
        (
            entities.iter().map(|entity| entity["id"].as_str().unwrap().to_owned()).collect(),
            extraction.clone(),
        )
    };
    assert_eq!(
        ids(json!({"renderedManifestsPath": "rendered/prod.yaml"})).0,
        ["ConfigMap:rendered"]
    );
    assert_eq!(ids(json!({"exclude": ["rendered/**"]})).0, ["ConfigMap:other"]);
    let (all, extraction) = ids(json!({}));
    assert_eq!(all, ["ConfigMap:other", "ConfigMap:rendered"]);
    let limitations = extraction["metadata"]["limitations"].to_string();
    assert!(limitations.contains("1 file in Helm charts' templates"), "{limitations}");

    // A revision without the rendered file has no resources, rather than the repository's others.
    let (none, absent) = ids(json!({"renderedManifestsPath": "rendered/staging.yaml"}));
    assert!(none.is_empty());
    assert_eq!(absent["presence"], "absent");
    assert!(
        extract(
            root.path(),
            json!({"renderedManifestsPath": "rendered/prod.yaml", "paths": ["*.yaml"]})
        )
        .is_err()
    );
    assert!(extract(root.path(), json!({"paths": []})).is_err());
}
