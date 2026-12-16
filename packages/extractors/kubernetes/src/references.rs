//! What Kubernetes' own kinds refer to: the fields that name another object, or select one by its labels.

use crate::cluster::{Cluster, Reference, Resource};
use crate::object::{Object, group, object_id};
use projections_extractor_sdk::relationship;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Where a workload keeps its pods' template.
const WORKLOADS: [(&str, &str); 8] = [
    ("CronJob", "/spec/jobTemplate/spec/template"),
    ("DaemonSet", "/spec/template"),
    ("Deployment", "/spec/template"),
    ("Job", "/spec/template"),
    ("Pod", ""),
    ("ReplicaSet", "/spec/template"),
    ("ReplicationController", "/spec/template"),
    ("StatefulSet", "/spec/template"),
];

/// The template of a workload's pods (a Pod is its own), or `None` for another object.
fn pods(object: &Object) -> Option<&Value> {
    let (_, pointer) = WORKLOADS.iter().find(|(kind, _)| object.is(kind))?;
    object.value.pointer(pointer)
}

/// The items of a list, none when there isn't one.
fn each(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Collects one object's references, to objects in its own namespace unless it says otherwise.
struct Referrer<'a> {
    object: &'a Object,
    found: Vec<Reference>,
}

impl<'a> Referrer<'a> {
    fn new(object: &'a Object) -> Self {
        Referrer { object, found: vec![] }
    }

    /// A reference from `attribute` to the `kind` in `group` that `name` names, when it names one.
    fn to(&mut self, group: &str, kind: &str, name: &Value, attribute: impl Into<String>) {
        if let Some(name) = name.as_str().filter(|name| !name.is_empty()) {
            self.id(object_id(group, kind, self.object.namespace.as_deref(), name), attribute);
        }
    }

    fn id(&mut self, to: String, attribute: impl Into<String>) {
        self.found.push(Reference {
            from: self.object.id(),
            to,
            attribute: attribute.into(),
        });
    }
}

/// Puts each namespace around the objects in it, adding one no manifest declares.
pub(crate) fn namespaces(cluster: &mut Cluster) {
    let placed: Vec<(String, String)> = cluster
        .objects()
        .filter_map(|object| Some((object.namespace.clone()?, object.id())))
        .collect();
    let names: BTreeSet<&String> = placed.iter().map(|(namespace, _)| namespace).collect();
    for name in names {
        let id = object_id("", "Namespace", None, name);
        if cluster.resource(&id).is_none() {
            cluster.resources.push(Resource {
                entity: json!({"id": id, "kind": "resource-group", "label": name, "data": {"type": "Namespace"}, "confidence": "derived"}),
                object: None,
            });
        }
    }
    let around = placed
        .iter()
        .map(|(namespace, id)| relationship("contains", &object_id("", "Namespace", None, namespace), id));
    cluster.relationships.extend(around);
}

/// An Ingress refers to the Services it routes to and the Secrets of its certificates, and a Service to the workloads
/// whose pods it selects.
pub(crate) fn networking(cluster: &mut Cluster) {
    let workloads: Vec<(&Object, &Value)> = cluster
        .objects()
        .filter_map(|object| Some((object, &pods(object)?["metadata"]["labels"])))
        .collect();
    let mut found = vec![];
    for object in cluster.objects() {
        let mut from = Referrer::new(object);
        let spec = &object.value["spec"];
        if object.is("Ingress") {
            ingress(&mut from, spec);
        } else if object.is("Service")
            // It is another name for a host outside the cluster, whatever its selector says.
            && spec["type"] != "ExternalName"
            && let Some(selector) = spec["selector"].as_object().filter(|selector| !selector.is_empty())
        {
            for (workload, labels) in &workloads {
                if workload.namespace == object.namespace && selector.iter().all(|(key, value)| labels.get(key) == Some(value)) {
                    from.id(workload.id(), "spec.selector");
                }
            }
        }
        found.extend(from.found);
    }
    cluster.refer(found);
}

fn ingress(from: &mut Referrer, spec: &Value) {
    // `serviceName` is how versions before networking.k8s.io/v1 name a backend's Service.
    let mut backend = |backend: &Value, attribute: String| {
        from.to("", "Service", &backend["service"]["name"], attribute.clone());
        from.to("", "Service", &backend["serviceName"], attribute);
    };
    backend(&spec["defaultBackend"], "spec.defaultBackend".into());
    backend(&spec["backend"], "spec.backend".into());
    for rule in each(&spec["rules"]) {
        let host = rule["host"].as_str().unwrap_or("*");
        for path in each(&rule["http"]["paths"]) {
            backend(&path["backend"], format!("{host}{}", path["path"].as_str().unwrap_or("/")));
        }
    }
    for tls in each(&spec["tls"]) {
        from.to("", "Secret", &tls["secretName"], "spec.tls");
    }
}

/// A workload refers to what its pods run with: ConfigMaps, Secrets, volume claims and a ServiceAccount.
pub(crate) fn workloads(cluster: &mut Cluster) {
    let mut found = vec![];
    for object in cluster.objects() {
        let Some(pod) = pods(object).map(|template| &template["spec"]) else {
            continue;
        };
        let mut from = Referrer::new(object);
        from.to("", "ServiceAccount", &pod["serviceAccountName"], "serviceAccountName");
        for secret in each(&pod["imagePullSecrets"]) {
            from.to("", "Secret", &secret["name"], "imagePullSecrets");
        }
        for volume in each(&pod["volumes"]) {
            let attribute = format!("volumes[{}]", volume["name"].as_str().unwrap_or_default());
            from.to("", "ConfigMap", &volume["configMap"]["name"], &attribute);
            from.to("", "Secret", &volume["secret"]["secretName"], &attribute);
            from.to(
                "",
                "PersistentVolumeClaim",
                &volume["persistentVolumeClaim"]["claimName"],
                &attribute,
            );
            for source in each(&volume["projected"]["sources"]) {
                from.to("", "ConfigMap", &source["configMap"]["name"], &attribute);
                from.to("", "Secret", &source["secret"]["name"], &attribute);
            }
        }
        for list in ["initContainers", "containers"] {
            for container in each(&pod[list]) {
                environment(
                    &mut from,
                    container,
                    &format!("{list}[{}]", container["name"].as_str().unwrap_or_default()),
                );
            }
        }
        found.extend(from.found);
    }
    cluster.refer(found);
}

/// What a container's environment reads.
fn environment(from: &mut Referrer, container: &Value, path: &str) {
    for source in each(&container["envFrom"]) {
        from.to("", "ConfigMap", &source["configMapRef"]["name"], format!("{path}.envFrom"));
        from.to("", "Secret", &source["secretRef"]["name"], format!("{path}.envFrom"));
    }
    for variable in each(&container["env"]) {
        let attribute = format!("{path}.env[{}]", variable["name"].as_str().unwrap_or_default());
        let value = &variable["valueFrom"];
        from.to("", "ConfigMap", &value["configMapKeyRef"]["name"], &attribute);
        from.to("", "Secret", &value["secretKeyRef"]["name"], &attribute);
    }
}

/// A HorizontalPodAutoscaler refers to what it scales.
pub(crate) fn scaling(cluster: &mut Cluster) {
    let mut found = vec![];
    for object in cluster.objects().filter(|object| object.is("HorizontalPodAutoscaler")) {
        let target = &object.value["spec"]["scaleTargetRef"];
        let mut from = Referrer::new(object);
        if let Some(kind) = target["kind"].as_str() {
            let group = group(target["apiVersion"].as_str().unwrap_or_default());
            from.to(group, kind, &target["name"], "spec.scaleTargetRef");
        }
        found.extend(from.found);
    }
    cluster.refer(found);
}

/// A RoleBinding or ClusterRoleBinding refers to the role it grants and the ServiceAccounts it grants it to.
pub(crate) fn access(cluster: &mut Cluster) {
    const RBAC: &str = "rbac.authorization.k8s.io";
    let mut found = vec![];
    for object in cluster
        .objects()
        .filter(|object| object.is("RoleBinding") || object.is("ClusterRoleBinding"))
    {
        let mut from = Referrer::new(object);
        let role = &object.value["roleRef"];
        match (role["kind"].as_str(), role["name"].as_str()) {
            (Some("ClusterRole"), Some(name)) => from.id(object_id(RBAC, "ClusterRole", None, name), "roleRef"),
            (Some("Role"), _) => from.to(RBAC, "Role", &role["name"], "roleRef"),
            _ => {}
        }
        for subject in each(&object.value["subjects"]).filter(|subject| subject["kind"] == "ServiceAccount") {
            let namespace = subject["namespace"].as_str().or(object.namespace.as_deref());
            if let Some(name) = subject["name"].as_str() {
                from.id(object_id("", "ServiceAccount", namespace, name), "subjects");
            }
        }
        found.extend(from.found);
    }
    cluster.refer(found);
}
