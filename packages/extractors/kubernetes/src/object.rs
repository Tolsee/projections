//! One Kubernetes object as a manifest declares it ([`Object`]), and how it is identified.

use serde_json::Value;

/// The API groups without a domain: the core group and those Kubernetes had before groups were named for one.
const UNQUALIFIED_GROUPS: [&str; 6] = ["", "apps", "autoscaling", "batch", "extensions", "policy"];

/// API groups whose files look like objects but describe a tool's configuration or a software catalog, not a cluster.
const OTHER_GROUPS: [&str; 5] = [
    "backstage.io",
    "config.kubernetes.io",
    "kind.x-k8s.io",
    "kustomize.config.k8s.io",
    "kubeadm.k8s.io",
];

/// Kubernetes' own kinds that live in no namespace.
const CLUSTER_KINDS: [&str; 20] = [
    "APIService",
    "CSIDriver",
    "CSINode",
    "CertificateSigningRequest",
    "ClusterRole",
    "ClusterRoleBinding",
    "ComponentStatus",
    "CustomResourceDefinition",
    "FlowSchema",
    "GatewayClass",
    "IngressClass",
    "MutatingWebhookConfiguration",
    "Namespace",
    "Node",
    "PersistentVolume",
    "PriorityClass",
    "PriorityLevelConfiguration",
    "RuntimeClass",
    "StorageClass",
    "ValidatingWebhookConfiguration",
];

/// A Kubernetes object, and where it was read.
#[derive(Clone, Debug)]
pub struct Object {
    /// The object as its manifest writes it.
    pub value: Value,
    /// The namespace it is in: its own, else the one the definition gives; `None` for a cluster-wide object, or one
    /// whose namespace nothing says.
    pub namespace: Option<String>,
    /// The manifest's path.
    pub source: String,
    /// The line its document starts at, when that is known.
    pub line: Option<usize>,
}

impl Object {
    /// The object `value` declares, or `None` when it isn't one: an object has an `apiVersion` in a cluster's API
    /// group, a `kind` and a name. `namespace` is where Kubernetes' own namespaced kinds go when they name none.
    pub(crate) fn read(value: &Value, namespace: Option<&str>, source: &str, line: Option<usize>) -> Option<Self> {
        let object = Object {
            value: value.clone(),
            namespace: None,
            source: source.to_owned(),
            line,
        };
        value["apiVersion"].as_str()?;
        let group = object.group();
        let known = UNQUALIFIED_GROUPS.contains(&group) || (group.contains('.') && !OTHER_GROUPS.contains(&group));
        if !known || object.kind().is_empty() || object.name().is_empty() {
            return None;
        }
        let own = object.builtin();
        let cluster_wide = own && CLUSTER_KINDS.contains(&object.kind());
        let declared = value["metadata"]["namespace"].as_str().filter(|name| !name.is_empty());
        // Whether a custom resource is namespaced is its definition's to say, so it isn't given a namespace.
        let namespace = declared.or(namespace.filter(|_| own)).filter(|_| !cluster_wide);
        Some(Object {
            namespace: namespace.map(str::to_owned),
            ..object
        })
    }

    /// Its API group, empty for the core group.
    pub fn group(&self) -> &str {
        group(self.api_version())
    }

    /// Its `apiVersion`, such as `apps/v1`.
    pub fn api_version(&self) -> &str {
        self.value["apiVersion"].as_str().unwrap_or_default()
    }

    /// Its `kind`, such as `Deployment`.
    pub fn kind(&self) -> &str {
        self.value["kind"].as_str().unwrap_or_default()
    }

    /// Its name, or the prefix Kubernetes generates one from.
    pub fn name(&self) -> &str {
        let metadata = &self.value["metadata"];
        metadata["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .or(metadata["generateName"].as_str())
            .unwrap_or_default()
    }

    /// The value of its annotation `name`.
    pub fn annotation(&self, name: &str) -> Option<&str> {
        self.value["metadata"]["annotations"][name].as_str()
    }

    /// Whether its group is one of Kubernetes' own, rather than a custom resource's.
    pub fn builtin(&self) -> bool {
        let group = self.group();
        UNQUALIFIED_GROUPS.contains(&group) || group.ends_with(".k8s.io")
    }

    /// Whether it is Kubernetes' own `kind`, in whichever group and version it is written.
    pub fn is(&self, kind: &str) -> bool {
        self.builtin() && self.kind() == kind
    }

    /// Its resource's ID.
    pub fn id(&self) -> String {
        object_id(self.group(), self.kind(), self.namespace.as_deref(), self.name())
    }
}

/// The group of an `apiVersion`: `apps` of `apps/v1`, and empty for the core group's `v1`.
pub(crate) fn group(api_version: &str) -> &str {
    api_version.rsplit_once('/').map_or("", |(group, _)| group)
}

/// The ID of an object's resource: `apps/Deployment:shop/api`, `Service:shop/api` in the core group, and
/// `Namespace:shop` without a namespace. The API version isn't part of it, so moving to a newer one modifies the
/// object rather than replacing it; nor is the retired `extensions` group, whose kinds read as in the group they moved to.
pub fn object_id(group: &str, kind: &str, namespace: Option<&str>, name: &str) -> String {
    let group = match (group, kind) {
        ("extensions", "Ingress" | "NetworkPolicy") => "networking.k8s.io",
        ("extensions", "PodSecurityPolicy") => "policy",
        ("extensions", _) => "apps",
        (group, _) => group,
    };
    let group = if group.is_empty() { String::new() } else { format!("{group}/") };
    let namespace = namespace.map(|name| format!("{name}/")).unwrap_or_default();
    format!("{group}{kind}:{namespace}{name}")
}
