use crate::{Manifest, defaults, extract, in_chart_templates};
use serde_json::{Value, json};

fn read(text: &str, namespace: Option<&str>) -> (Value, Vec<String>) {
    extract(&[Manifest::selected("a.yaml", text.to_owned())], namespace, defaults()).unwrap()
}

fn ids(extraction: &Value) -> Vec<&str> {
    let entities = extraction["entities"].as_array().unwrap();
    entities.iter().map(|entity| entity["id"].as_str().unwrap()).collect()
}

/// Each reference, `from -> to`.
fn references(extraction: &Value) -> Vec<String> {
    let relationships = extraction["relationships"].as_array().unwrap();
    relationships
        .iter()
        .filter(|edge| edge["kind"] == "references")
        .map(|edge| format!("{} -> {}", edge["from"].as_str().unwrap(), edge["to"].as_str().unwrap()))
        .collect()
}

#[test]
fn only_a_clusters_objects_are_read() {
    let (extraction, skipped) = read(
        "apiVersion: backstage.io/v1alpha1\nkind: Component\nmetadata: {name: app}\n---\n\
         apiVersion: kustomize.config.k8s.io/v1beta1\nkind: Kustomization\nmetadata: {name: app}\n---\n\
         apiVersion: skaffold/v4beta6\nkind: Config\nmetadata: {name: app}\n---\n\
         apiVersion: v1\nkind: Config\nusers: [{name: admin, user: {token: never}}]\n---\n\
         replicas: 1\n---\n---\n\
         apiVersion: v1\nkind: ConfigMap\nmetadata: {name: app}\n",
        None,
    );
    assert_eq!(ids(&extraction), ["ConfigMap:app"]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(extraction["metadata"]["objects"], 1);
}

#[test]
fn a_lists_items_are_objects_and_a_repeated_one_is_kept_once() {
    let (extraction, skipped) = read(
        "apiVersion: v1\nkind: List\nitems:\n\
         - {apiVersion: v1, kind: ConfigMap, metadata: {name: a}, data: {from: first}}\n\
         - {apiVersion: v1, kind: ConfigMap, metadata: {name: a}, data: {from: second}}\n",
        None,
    );
    assert_eq!(ids(&extraction), ["ConfigMap:a"]);
    assert_eq!(extraction["entities"][0]["data"]["values"]["data.from"], "first");
    assert_eq!(skipped, ["`ConfigMap:a` in `a.yaml`, already declared in `a.yaml`"]);
}

#[test]
fn the_given_namespace_is_for_kubernetes_own_namespaced_kinds() {
    let (extraction, _) = read(
        "apiVersion: v1\nkind: ConfigMap\nmetadata: {name: app}\n---\n\
         apiVersion: rbac.authorization.k8s.io/v1\nkind: ClusterRole\nmetadata: {name: app}\n---\n\
         apiVersion: example.com/v1\nkind: Widget\nmetadata: {name: app}\n",
        Some("shop"),
    );
    assert_eq!(
        ids(&extraction),
        [
            "ConfigMap:shop/app",
            "Namespace:shop",
            "example.com/Widget:app",
            "rbac.authorization.k8s.io/ClusterRole:app"
        ]
    );
}

#[test]
fn a_newer_api_version_is_the_same_object() {
    let ingress = |version: &str, backend: &str| {
        let (extraction, _) = read(
            &format!(
                "apiVersion: {version}\nkind: Ingress\nmetadata: {{name: web}}\nspec: {{rules: [{{http: {{paths: [{{backend: {backend}}}]}}}}]}}\n---\n\
                 apiVersion: v1\nkind: Service\nmetadata: {{name: web}}\n"
            ),
            None,
        );
        (ids(&extraction).join(" "), references(&extraction))
    };
    let old = ingress("extensions/v1beta1", "{serviceName: web, servicePort: 80}");
    assert_eq!(old, ingress("networking.k8s.io/v1", "{service: {name: web}}"));
    assert_eq!(old.1, ["networking.k8s.io/Ingress:web -> Service:web"]);
}

#[test]
fn a_service_selects_only_workloads_with_all_its_labels_in_its_namespace() {
    let pod = |namespace: &str, name: &str, labels: Value| json!({"apiVersion": "v1", "kind": "Pod", "metadata": {"name": name, "namespace": namespace, "labels": labels}});
    let service = |name: &str, selector: Value| json!({"apiVersion": "v1", "kind": "Service", "metadata": {"name": name, "namespace": "a"}, "spec": {"selector": selector}});
    let objects = [
        pod("a", "both", json!({"app": "x", "tier": "web"})),
        pod("a", "one", json!({"app": "x"})),
        pod("b", "elsewhere", json!({"app": "x", "tier": "web"})),
        service("web", json!({"app": "x", "tier": "web"})),
        // Without a selector, its endpoints are managed elsewhere.
        service("external", json!({})),
    ];
    let (extraction, _) = read(&json!({"apiVersion": "v1", "kind": "List", "items": objects}).to_string(), None);
    assert_eq!(references(&extraction), ["Service:a/web -> Pod:a/both"]);
}

#[test]
fn references_to_what_no_manifest_declares_are_counted() {
    let (extraction, _) = read(
        "apiVersion: rbac.authorization.k8s.io/v1\nkind: ClusterRoleBinding\nmetadata: {name: ops}\n\
         roleRef: {kind: ClusterRole, name: cluster-admin}\n\
         subjects: [{kind: ServiceAccount, name: ops, namespace: tools}, {kind: User, name: someone}]\n---\n\
         apiVersion: v1\nkind: ServiceAccount\nmetadata: {name: ops, namespace: tools}\n",
        None,
    );
    assert_eq!(
        references(&extraction),
        ["rbac.authorization.k8s.io/ClusterRoleBinding:ops -> ServiceAccount:tools/ops"]
    );
    assert_eq!(extraction["metadata"]["unresolvedReferences"], 1);
}

#[test]
fn evidence_is_at_the_line_an_object_starts() {
    let (extraction, _) = read(
        "# Ours\n---\n# Source: a\napiVersion: v1\nkind: ConfigMap\nmetadata: {name: a}\n---\napiVersion: v1\nkind: ConfigMap\nmetadata: {name: b}\n",
        None,
    );
    let line = |index: usize| extraction["entities"][index]["evidence"][0]["location"]["line"].clone();
    assert_eq!([line(0), line(1)], [json!(4), json!(8)]);
}

#[test]
fn a_selected_file_that_isnt_yaml_is_skipped_and_rendered_manifests_must_be() {
    let template = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: {{ .Release.Name }}\n  labels: {{- x }}\n";
    let (extraction, skipped) = read(template, None);
    assert!(ids(&extraction).is_empty());
    assert_eq!(skipped, ["`a.yaml`, which isn't valid YAML; it looks like a template"]);
    let limitations = extraction["metadata"]["limitations"].to_string();
    assert!(limitations.contains("Skipped `a.yaml`"), "{limitations}");
    let error = extract(&[Manifest::rendered("prod.yaml", template.to_owned())], None, defaults()).unwrap_err();
    assert!(error.to_string().contains("render it first"), "{error:#}");
}

#[test]
fn a_charts_templates_are_told_from_other_templates_directories() {
    let files = ["a/Chart.yaml", "a/templates/x.yaml", "b/templates/x.yaml", "c-templates/x.yaml"].map(str::to_owned);
    assert!(in_chart_templates("a/templates/x.yaml", &files));
    assert!(!in_chart_templates("b/templates/x.yaml", &files));
    assert!(!in_chart_templates("c-templates/x.yaml", &files));
}
