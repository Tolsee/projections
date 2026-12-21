//! The resources a shop's manifests declare at two revisions, and their comparison.
//!
//! `shop/before` and `shop/after` are its manifests before and after a change that renames a Deployment's pod label
//! but not its Service's selector, lets its Role read Secrets, releases a new image and adds a worker. Their
//! extractions are goldens (`PROJECTIONS_UPDATE_GOLDEN=1` rewrites them).

use projections_extractor_kubernetes_resources::{collect, programs, requires_trust};
use projections_extractor_sdk::testing::{self, Process, golden};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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

/// A chart's repository, and the definition's `helm` input for it.
fn shop_chart() -> (tempfile::TempDir, Value) {
    let root = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("charts/shop/Chart.yaml", "apiVersion: v2\nname: shop\nversion: 1.0.0\n"),
        ("charts/shop/templates/api.yaml", "{{ raw }}\n"),
        ("charts/shop/charts/cache/templates/config.yaml", "{{ raw }}\n"),
        ("prod.yaml", "replicas: 2\n"),
        ("other.yaml", "apiVersion: v1\nkind: ConfigMap\nmetadata: {name: other}\n"),
    ] {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let helm = json!({"chart": "charts/shop", "values": ["prod.yaml", "absent.yaml"], "releaseName": "shop", "namespace": "shop"});
    (root, helm)
}

/// The extraction of `inputs` where `helm` writes `renders` in turn, and the commands that ran.
fn helm(root: &Path, inputs: Value, trusted: bool, renders: &[&str]) -> (anyhow::Result<Value>, Vec<Vec<String>>) {
    let calls = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let (recorded, renders) = (calls.clone(), renders.iter().map(|text| (*text).to_owned()).collect::<Vec<_>>());
    let mut host = Process::new(root);
    host.trusted = trusted;
    host.runner = Some(Arc::new(move |argv: &[String], _cwd: &Path| {
        let mut calls = recorded.lock().unwrap();
        calls.push(argv.to_vec());
        Ok(projections_extractor_sdk::Output {
            stdout: renders[(calls.len() - 1) % renders.len()].clone(),
            stderr: String::new(),
        })
    }));
    let mut files = vec![];
    listed(root, root, &mut files);
    files.sort();
    let definition = json!({"id": "cluster", "extractor": "kubernetes-resources", "inputs": inputs});
    let extraction = testing::extract(&host.context(root, definition).with_files(files), collect);
    if let Ok(extraction) = &extraction {
        projections_engine::normalize(extraction, "").unwrap();
    }
    let calls = calls.lock().unwrap().clone();
    (extraction, calls)
}

fn entity<'a>(extraction: &'a Value, id: &str) -> &'a Value {
    let entities = extraction["entities"].as_array().unwrap();
    entities
        .iter()
        .find(|entity| entity["id"] == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

const RENDERED: &str = "---
# Source: shop/charts/cache/templates/config.yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: cache
---
# Source: shop/templates/api.yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: api
---
# Source: shop/charts/packed/templates/config.yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: packed
";

#[test]
fn a_chart_is_rendered_by_the_users_helm_only_with_trust() {
    let (root, chart) = shop_chart();
    let inputs = json!({"helm": chart});
    assert!(requires_trust(&inputs) && !requires_trust(&json!({"paths": ["*.yaml"]})) && !requires_trust(&json!({"helm": null})));
    assert_eq!(programs(&inputs).len(), 1);
    assert!(programs(&json!({})).is_empty());

    let (refused, calls) = helm(root.path(), inputs.clone(), false, &[RENDERED]);
    assert!(format!("{:#}", refused.unwrap_err()).contains("pass --trust"));
    assert!(calls.is_empty(), "nothing runs without trust");

    let (extraction, calls) = helm(root.path(), inputs, true, &[RENDERED]);
    let extraction = extraction.unwrap();
    let command = [
        "helm",
        "template",
        "shop",
        "./charts/shop",
        "--skip-tests",
        "--namespace",
        "shop",
        "--values",
        "./prod.yaml",
    ];
    assert_eq!(calls, [command, command], "the values file the revision lacks is left out");
    // The chart's objects are in the release's namespace, each read from its template, and no other file is read.
    for (name, source) in [
        ("api", "charts/shop/templates/api.yaml"),
        ("cache", "charts/shop/charts/cache/templates/config.yaml"),
        ("packed", "charts/shop/Chart.yaml"),
    ] {
        let object = entity(&extraction, &format!("ConfigMap:shop/{name}"));
        assert_eq!(object["evidence"], json!([{"kind": "file", "source": source}]));
    }
    assert!(!extraction.to_string().contains("other"));
    let limitations = extraction["metadata"]["limitations"].to_string();
    assert!(!limitations.contains("makes up"), "{limitations}");
}

#[test]
fn a_charts_paths_are_read_beside_it_and_a_revision_without_it_has_nothing() {
    let (root, chart) = shop_chart();
    let (both, _) = helm(root.path(), json!({"helm": chart, "paths": ["other.yaml"]}), true, &[RENDERED]);
    let both = both.unwrap();
    entity(&both, "ConfigMap:shop/other");
    entity(&both, "ConfigMap:shop/api");

    let (absent, calls) = helm(root.path(), json!({"helm": {"chart": "charts/new"}}), true, &[RENDERED]);
    assert_eq!(absent.unwrap()["presence"], "absent");
    assert!(calls.is_empty());

    for inputs in [
        json!({"helm": {"chart": "../outside"}}),
        json!({"helm": {}}),
        json!({"helm": chart, "renderedManifestsPath": "other.yaml"}),
    ] {
        let (failed, calls) = helm(root.path(), inputs.clone(), true, &[RENDERED]);
        assert!(failed.is_err() && calls.is_empty(), "{inputs}");
    }
}

#[test]
fn nothing_a_definition_names_is_an_option_or_a_url_to_helm() {
    let (root, chart) = shop_chart();
    // A folder and a values file named like a URL and like an option are the local ones to Helm.
    // Windows has no folder named `https:`, so there the chart is only named like an option.
    let (folder, given, checked) = if cfg!(windows) {
        ("--repo/shop", "--repo/shop", "./--repo/shop")
    } else {
        (
            "https:/charts.example/shop",
            "https://charts.example/shop",
            "./https:/charts.example/shop",
        )
    };
    for file in [&format!("{folder}/Chart.yaml"), "--post-renderer=run.yaml"] {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "name: shop\n").unwrap();
    }
    let named = json!({"chart": given, "values": ["--post-renderer=run.yaml"]});
    let (extraction, calls) = helm(root.path(), json!({"helm": named}), true, &[RENDERED]);
    extraction.unwrap();
    assert_eq!(
        calls[0],
        [
            "helm",
            "template",
            "release",
            checked,
            "--skip-tests",
            "--values",
            "./--post-renderer=run.yaml"
        ]
    );

    for (name, value) in [
        ("releaseName", "--post-renderer=run"),
        ("releaseName", "-shop"),
        ("releaseName", "Shop"),
        ("releaseName", "shop..prod"),
        ("releaseName", ""),
        ("releaseName", &"a".repeat(54)),
        ("namespace", "--kubeconfig=other"),
        ("namespace", "shop.prod"),
    ] {
        let mut named = chart.clone();
        named[name] = json!(value);
        let (failed, calls) = helm(root.path(), json!({"helm": named}), true, &[RENDERED]);
        let error = format!("{:#}", failed.unwrap_err());
        assert!(error.contains(&format!("inputs.helm.{name} must be")), "{error}");
        assert!(calls.is_empty(), "{value} never reaches Helm");
    }
    // Helm splits a values file's name at a comma and trims a chart's, so neither is given a name it would read as
    // another path than the one checked.
    for named in [
        json!({"chart": "charts/shop", "values": ["x,/outside/values.yaml"]}),
        json!({"chart": "charts/shop", "values": ["p,../values.yaml", "absent,-"]}),
    ] {
        let (failed, calls) = helm(root.path(), json!({"helm": named}), true, &[RENDERED]);
        let error = format!("{:#}", failed.unwrap_err());
        assert!(error.contains("may not name a file with a comma"), "{error}");
        assert!(calls.is_empty(), "{named}");
    }
    // Helm reads a values file's name up to a line break.
    let broken = json!({"chart": "charts/shop", "values": ["prod.yaml\nx"]});
    let (failed, calls) = helm(root.path(), json!({"helm": broken}), true, &[RENDERED]);
    let error = format!("{:#}", failed.unwrap_err());
    assert!(error.contains("control character") && calls.is_empty(), "{error}");
    // Windows has no folder whose name ends with a space.
    let spaced = [
        ("sp ", "sp "),
        ("charts/app ", "charts/app /"),
        ("charts/ in/app", "charts/ in/app"),
    ];
    for (folder, chart) in spaced.into_iter().filter(|_| !cfg!(windows)) {
        fs::create_dir_all(root.path().join(folder)).unwrap();
        fs::write(root.path().join(folder).join("Chart.yaml"), "name: shop\n").unwrap();
        let (failed, calls) = helm(root.path(), json!({"helm": {"chart": chart}}), true, &[RENDERED]);
        let error = format!("{:#}", failed.unwrap_err());
        assert!(error.contains("begins or ends with white space"), "{error}");
        assert!(calls.is_empty(), "{chart}");
    }
    for (name, length, accepted) in [("releaseName", 53, true), ("namespace", 63, true), ("namespace", 64, false)] {
        let mut named = chart.clone();
        named[name] = json!("a".repeat(length));
        let (extraction, _) = helm(root.path(), json!({"helm": named}), true, &[RENDERED]);
        assert_eq!(extraction.is_ok(), accepted, "{name} of {length}");
    }
    let mut named = chart.clone();
    named["releaseName"] = json!("shop-2.prod");
    assert!(helm(root.path(), json!({"helm": named}), true, &[RENDERED]).0.is_ok());
}

#[test]
fn what_a_chart_makes_up_on_each_render_is_no_change() {
    let (root, chart) = shop_chart();
    let render = |password: &str, tag: &str| {
        format!(
            "---\n# Source: shop/templates/api.yaml\napiVersion: v1\nkind: Pod\nmetadata:\n  name: api\n  annotations:\n    checksum/config: {password}\nspec:\n  containers:\n    - {{name: api, image: 'api:{tag}'}}\n---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: run-{password}\n"
        )
    };
    let extract = |renders: [&str; 2], tag: &str| {
        let renders = renders.map(|password| render(password, tag));
        let (extraction, _) = helm(root.path(), json!({"helm": chart}), true, &[&renders[0], &renders[1]]);
        extraction.unwrap()
    };
    let before = extract(["a1", "b2"], "1");
    let values = &entity(&before, "Pod:shop/api")["data"]["values"];
    assert_eq!(values["metadata.annotations[checksum/config]"], "(differs on every render)");
    assert_eq!(values["spec.containers[api].image"], "api:1");
    let limitations = before["metadata"]["limitations"].to_string();
    assert!(
        limitations.contains("makes up 1 value each time") && limitations.contains("name of 1 object"),
        "{limitations}"
    );

    let compare = |after: &Value| projections_comparator_default::compare(&before, after, &json!({})).unwrap();
    let pod = "Pod:shop/api";
    assert!(status(&compare(&extract(["c3", "d4"], "1")), pod).is_none_or(|status| status == "unchanged"));
    assert_eq!(status(&compare(&extract(["c3", "d4"], "2")), pod), Some("modified"));
}

#[test]
fn a_chart_that_renders_invalid_yaml_fails_without_quoting_it() {
    let (root, chart) = shop_chart();
    let invalid = "apiVersion: v1\nkind: Secret\nmetadata: {name: db}\nstringData:\n  password: fixture-password: [x\n";
    let (failed, _) = helm(root.path(), json!({"helm": chart}), true, &[invalid]);
    let error = format!("{:#}", failed.unwrap_err());
    assert!(error.contains("helm template charts/shop isn't valid YAML"), "{error}");
    assert!(!error.contains("fixture-password"), "{error}");
}
