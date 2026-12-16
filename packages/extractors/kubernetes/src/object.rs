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

/// Kubernetes' own kinds by group: those in a namespace, then those that are cluster-wide. A group's name alone doesn't
/// tell: custom resources have `.k8s.io` groups too (`gateway.networking.k8s.io`, `snapshot.storage.k8s.io`).
const BUILT_IN_KINDS: &[(&str, &[&str], &[&str])] = &[
    (
        "",
        &[
            "Binding",
            "ConfigMap",
            "Endpoints",
            "Event",
            "LimitRange",
            "PersistentVolumeClaim",
            "Pod",
            "PodTemplate",
            "ReplicationController",
            "ResourceQuota",
            "Secret",
            "Service",
            "ServiceAccount",
        ],
        &["ComponentStatus", "Namespace", "Node", "PersistentVolume"],
    ),
    (
        "admissionregistration.k8s.io",
        &[],
        &[
            "MutatingAdmissionPolicy",
            "MutatingAdmissionPolicyBinding",
            "MutatingWebhookConfiguration",
            "ValidatingAdmissionPolicy",
            "ValidatingAdmissionPolicyBinding",
            "ValidatingWebhookConfiguration",
        ],
    ),
    ("apiextensions.k8s.io", &[], &["CustomResourceDefinition"]),
    ("apiregistration.k8s.io", &[], &["APIService"]),
    (
        "apps",
        &["ControllerRevision", "DaemonSet", "Deployment", "ReplicaSet", "StatefulSet"],
        &[],
    ),
    ("autoscaling", &["HorizontalPodAutoscaler"], &[]),
    ("batch", &["CronJob", "Job"], &[]),
    ("certificates.k8s.io", &[], &["CertificateSigningRequest", "ClusterTrustBundle"]),
    ("coordination.k8s.io", &["Lease", "LeaseCandidate"], &[]),
    ("discovery.k8s.io", &["EndpointSlice"], &[]),
    ("events.k8s.io", &["Event"], &[]),
    ("flowcontrol.apiserver.k8s.io", &[], &["FlowSchema", "PriorityLevelConfiguration"]),
    ("internal.apiserver.k8s.io", &[], &["StorageVersion"]),
    (
        "networking.k8s.io",
        &["Ingress", "NetworkPolicy"],
        &["IPAddress", "IngressClass", "ServiceCIDR"],
    ),
    ("node.k8s.io", &[], &["RuntimeClass"]),
    ("policy", &["PodDisruptionBudget"], &["PodSecurityPolicy"]),
    (
        "rbac.authorization.k8s.io",
        &["Role", "RoleBinding"],
        &["ClusterRole", "ClusterRoleBinding"],
    ),
    (
        "resource.k8s.io",
        &["ResourceClaim", "ResourceClaimTemplate"],
        &["DeviceClass", "DeviceTaintRule", "ResourceSlice"],
    ),
    ("scheduling.k8s.io", &[], &["PriorityClass"]),
    (
        "storage.k8s.io",
        &["CSIStorageCapacity"],
        &["CSIDriver", "CSINode", "StorageClass", "VolumeAttachment", "VolumeAttributesClass"],
    ),
    ("storagemigration.k8s.io", &[], &["StorageVersionMigration"]),
];

/// The kinds of the retired `extensions` group, and the group each moved to.
const MOVED_KINDS: [(&str, &str); 8] = [
    ("DaemonSet", "apps"),
    ("Deployment", "apps"),
    ("HorizontalPodAutoscaler", "autoscaling"),
    ("Ingress", "networking.k8s.io"),
    ("Job", "batch"),
    ("NetworkPolicy", "networking.k8s.io"),
    ("PodSecurityPolicy", "policy"),
    ("ReplicaSet", "apps"),
];

/// The group `kind` is in now: the one it moved to from `extensions`, else `group`.
fn current_group<'a>(group: &'a str, kind: &str) -> &'a str {
    let moved = MOVED_KINDS.iter().find(|(moved, _)| group == "extensions" && *moved == kind);
    moved.map_or(group, |(_, group)| group)
}

/// Whether Kubernetes' own `kind` in `group` is in a namespace, or `None` for a custom resource's.
fn namespaced(group: &str, kind: &str) -> Option<bool> {
    let group = current_group(group, kind);
    let (_, namespaced, cluster) = BUILT_IN_KINDS.iter().find(|(built_in, ..)| *built_in == group)?;
    if namespaced.contains(&kind) {
        Some(true)
    } else {
        cluster.contains(&kind).then_some(false)
    }
}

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
    /// Which object it is of those Kubernetes generates a name for from the same prefix, from 1: each is an object of
    /// its own, told apart only by its position.
    pub occurrence: usize,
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
            occurrence: 1,
        };
        value["apiVersion"].as_str()?;
        let group = object.group();
        let known = UNQUALIFIED_GROUPS.contains(&group) || (group.contains('.') && !OTHER_GROUPS.contains(&group));
        if !known || object.kind().is_empty() || object.name().is_empty() {
            return None;
        }
        let namespaced = namespaced(group, object.kind());
        let declared = value["metadata"]["namespace"].as_str().filter(|name| !name.is_empty());
        // Whether a custom resource is namespaced is its definition's to say, so it isn't given a namespace.
        let namespace = declared
            .or(namespace.filter(|_| namespaced == Some(true)))
            .filter(|_| namespaced != Some(false));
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

    /// Whether Kubernetes generates its name, from the prefix [`Object::name`] gives.
    pub fn generated(&self) -> bool {
        self.value["metadata"]["name"].as_str().is_none_or(str::is_empty)
    }

    /// Its name as it is shown: one Kubernetes generates is its prefix and `*` (`migrate-*`), which no name can hold.
    pub fn label(&self) -> String {
        match (self.generated(), self.occurrence) {
            (false, _) => self.name().to_owned(),
            (true, 1) => format!("{}*", self.name()),
            (true, occurrence) => format!("{}*#{occurrence}", self.name()),
        }
    }

    /// Whether it is one of Kubernetes' own kinds, rather than a custom resource.
    pub fn builtin(&self) -> bool {
        namespaced(self.group(), self.kind()).is_some()
    }

    /// Whether it is Kubernetes' own `kind`, in whichever group and version it is written.
    pub fn is(&self, kind: &str) -> bool {
        self.builtin() && self.kind() == kind
    }

    /// Its resource's ID.
    pub fn id(&self) -> String {
        object_id(self.group(), self.kind(), self.namespace.as_deref(), &self.label())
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
    let group = current_group(group, kind);
    let group = if group.is_empty() { String::new() } else { format!("{group}/") };
    let namespace = namespace.map(|name| format!("{name}/")).unwrap_or_default();
    format!("{group}{kind}:{namespace}{name}")
}
