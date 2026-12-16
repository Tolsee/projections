//! Maps one Tetragon `TracingPolicy` or `TracingPolicyNamespaced` to the
//! runtime policy vocabulary (docs/models/runtime-policy-model.md).
//!
//! Field names follow Tetragon's CRD types:
//! <https://github.com/cilium/tetragon/blob/main/pkg/k8s/apis/cilium.io/v1alpha1/types.go>.

mod actions;
mod conditions;
mod declarations;
mod emit;
mod fields;
mod probes;
mod resource;
mod selector;
mod subjects;
mod values;

use crate::scope::Workloads;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub use resource::add;

pub const ENGINE: &str = "tetragon";

/// One parsed policy document and where it came from.
pub struct Document<'a> {
    pub value: &'a Value,
    pub source: &'a str,
    pub line: Option<usize>,
    /// The YAML text of this document, to locate items for evidence.
    pub text: &'a str,
    pub templated: bool,
    /// Violations of the repository's own CRD, when one is given.
    pub invalid: Vec<String>,
}

/// Where a selector acts and what it does, for kernel profile checks.
#[derive(Clone)]
pub struct Site {
    pub selector: String,
    pub hook: String,
    pub actions: Vec<String>,
}

/// Everything the policies of one revision contribute.
#[derive(Default)]
pub struct Model {
    pub entities: Vec<Value>,
    pub hooks: BTreeMap<String, Value>,
    pub subjects: BTreeMap<String, Value>,
    pub relationships: Vec<Value>,
    pub limitations: BTreeSet<String>,
    /// Each policy's identity and the source that declared it.
    pub identities: BTreeMap<String, String>,
    /// Each policy's workload scope, for agent and workload checks.
    pub scopes: Vec<(String, Workloads)>,
    pub sites: Vec<Site>,
    /// Each policy's resource as it is declared, by the policy's ID, so a pass reads what the model doesn't keep (its
    /// labels and annotations, say) without parsing it again.
    pub resources: BTreeMap<String, Value>,
}

impl Model {
    /// An empty model to add one policy to, checking its identity against this
    /// model's; [`Model::commit`] keeps it, dropping it discards the policy.
    pub fn stage(&mut self) -> Model {
        Model {
            identities: std::mem::take(&mut self.identities),
            ..Model::default()
        }
    }

    /// Adds a staged policy's entities, hooks and the rest; [`add`] only
    /// appends and inserts, so this is the same as adding it here.
    pub fn commit(&mut self, staged: Model) {
        self.identities = staged.identities;
        self.entities.extend(staged.entities);
        for (key, hook) in staged.hooks {
            self.hooks.entry(key).or_insert(hook);
        }
        for (key, subject) in staged.subjects {
            self.subjects.entry(key).or_insert(subject);
        }
        self.relationships.extend(staged.relationships);
        self.limitations.extend(staged.limitations);
        self.scopes.extend(staged.scopes);
        self.sites.extend(staged.sites);
        self.resources.extend(staged.resources);
    }

    /// Discards a staged policy, keeping only the identities it borrowed.
    pub fn discard(&mut self, staged: Model) {
        self.identities = staged.identities;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Enforce,
    Monitor,
}

/// A declared list: its type, values and generation pattern.
type List = (Option<String>, Vec<String>, Option<String>);

struct Policy<'a> {
    policy: &'a str,
    name: &'a str,
    mode: Mode,
    lists: BTreeMap<String, List>,
    macros: BTreeMap<String, Map<String, Value>>,
    document: &'a Document<'a>,
    namespace: Option<String>,
}

#[derive(Default)]
struct Summary {
    probes: usize,
    selectors: usize,
    enforcing: usize,
    observing: usize,
    unknown: usize,
}

impl Summary {
    fn effect(&self) -> &'static str {
        if self.enforcing > 0 {
            "enforce"
        } else if self.unknown > 0 {
            "unknown"
        } else if self.observing > 0 {
            "observe"
        } else {
            "none"
        }
    }
}

struct Probe {
    hook: String,
    hook_label: String,
    hook_data: Value,
    data: Value,
    line: Option<usize>,
}
