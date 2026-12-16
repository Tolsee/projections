//! The core of the `tetragon-policies` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: which kernel and user-space hooks Tetragon `TracingPolicy` and `TracingPolicyNamespaced` resources observe
//! or enforce, under which conditions and for which workloads. The checked-in YAML is the policy, so reading it runs
//! nothing and needs no trust. The vocabulary is shared by every runtime policy extractor; see
//! `docs/models/runtime-policy-model.md`.
//!
//! The model is Tetragon's own: [`add`] reads one policy resource into a [`Model`] (the policy, its probes, hooks,
//! selectors and effects, and the [`Workloads`] it applies to, after Tetragon's filtering truth table), [`Crds`] checks
//! policies against the repository's CRDs, [`agent`], [`kernels`] and [`workloads`] add the deployment facts that
//! change what a policy means in practice, and [`selector`] and [`matches`] read and test Kubernetes label selectors.
//!
//! The built-in is [`defaults`], a composition of named passes over a [`Database`]: [`PASS_SOURCES`] finds the
//! manifests, [`PASS_CRDS`] reads the CRDs, [`PASS_POLICIES`] reads the policies, and [`PASS_AGENT`], [`PASS_KERNELS`]
//! and [`PASS_WORKLOADS`] add the deployment facts. A team's conventions are passes of its own: one before
//! [`PASS_WORKLOADS`] can teach [`Database::workload_kinds`] its own workload resources; one after [`PASS_POLICIES`]
//! can read what its policies' annotations say from [`Model::resources`]. [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_tetragon::{PASS_POLICIES, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // A policy's `security.example.com/owner` annotation names the team that owns it.
//!     let owners = Pass::new("owners", |database| {
//!         let model = &mut database.model;
//!         for entity in model.entities.iter_mut().filter(|entity| entity["kind"] == "policy") {
//!             let id = entity["id"].as_str().unwrap_or_default();
//!             let annotations = &model.resources[id]["metadata"]["annotations"];
//!             if let Some(owner) = annotations["security.example.com/owner"].as_str() {
//!                 entity["data"]["owner"] = owner.into();
//!             }
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_tetragon::main(defaults().after(PASS_POLICIES, [owners]))
//! }
//! ```

mod crd;
mod documents;
mod enrich;
mod hooks;
mod passes;
mod policy;
mod scope;
mod sources;
mod terms;

pub use crd::Crds;
pub use documents::read;
pub use enrich::{WorkloadKind, agent, kernels, workload_kinds, workloads};
pub use hooks::{function_category, function_stability, syscall, tracepoint_category};
pub use passes::{PASS_AGENT, PASS_CRDS, PASS_KERNELS, PASS_POLICIES, PASS_SOURCES, PASS_WORKLOADS, Pass, Passes, defaults};
pub use policy::{Document, ENGINE, Model, Site, add};
pub use scope::{Requirement, Selector, Workloads, matches, selector, selector_json, selector_terms};
pub use sources::{DEFAULT_PATHS, Source, matching, sources};
pub use terms::{Terms, escape};

use anyhow::Result;
use projections_extractor_sdk::{Context, extraction, strings, text};
use serde_json::{Map, Value, json};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "tetragon-policies";

/// The schema every extraction has.
pub const SCHEMA: &str = "architecture/v0";

/// The vocabulary every extraction declares, defined in `docs/models/runtime-policy-model.md`.
pub const VOCABULARY: &str = "runtime-policy/v0";

/// The policy kinds the CRDs are read for.
pub const POLICY_KINDS: [&str; 2] = ["TracingPolicy", "TracingPolicyNamespaced"];

/// What passes share: the revision they read and its namespace, the manifests, the CRDs, the workload kinds, and the
/// model of the policies and the facts the passes add to it.
pub struct Database<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// `inputs.namespace`: the namespace of namespaced policies and workloads that name none.
    pub namespace: Option<String>,
    /// The manifests to read, by [`PASS_SOURCES`].
    pub sources: Vec<Source>,
    /// Whether the policy set is present at the revision: whether any of what selects it exists, by [`PASS_SOURCES`].
    /// An absent policy set gains no deployment facts.
    pub present: bool,
    /// The repository's policy CRDs, by [`PASS_CRDS`] when `inputs.crdPath` names some that exist.
    pub crds: Option<Crds>,
    /// The policies and the facts about where they run, by [`PASS_POLICIES`], [`PASS_AGENT`], [`PASS_KERNELS`] and
    /// [`PASS_WORKLOADS`].
    pub model: Model,
    /// The labels of the sources that had policies, by [`PASS_POLICIES`]: the extraction's `metadata.sources`.
    pub read: Vec<String>,
    /// The workload kinds [`PASS_WORKLOADS`] reads: [`workload_kinds`], unless a pass changes them.
    pub workload_kinds: Vec<WorkloadKind>,
    /// More metadata of the extraction, beside its engine, policies, sources and limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Database<'c> {
    /// What passes start from for the revision `cx` examines. An `inputs.namespace` that isn't a string fails.
    pub fn new(cx: &'c Context) -> Result<Self> {
        let namespace = cx.definition()["inputs"]
            .get("namespace")
            .filter(|v| !v.is_null())
            .map(|v| text(v, "inputs.namespace").map(str::to_owned))
            .transpose()?;
        Ok(Database {
            cx,
            namespace,
            sources: vec![],
            present: false,
            crds: None,
            model: Model::default(),
            read: vec![],
            workload_kinds: workload_kinds(),
            metadata: Map::new(),
        })
    }

    /// The input `name` of the definition, unless it is absent or `null`.
    fn input(&self, name: &str) -> Option<&'c Value> {
        self.cx.definition()["inputs"].get(name).filter(|v| !v.is_null())
    }

    /// The sources pass: the manifests to read, and whether the policy set is present.
    pub fn find_sources(&mut self) -> Result<()> {
        let cx = self.cx;
        (self.sources, self.present) = sources(cx.root(), cx.files()?, cx.definition(), cx)?;
        Ok(())
    }

    /// The CRDs pass: the policy CRDs `inputs.crdPath` names, when some exist.
    pub fn read_crds(&mut self) -> Result<()> {
        let paths = match self.input("crdPath") {
            None => return Ok(()),
            Some(Value::String(path)) => vec![path.clone()],
            Some(paths) => strings(paths, "inputs.crdPath")?,
        };
        let mut present = vec![];
        for path in paths {
            if self.cx.input_exists(&path)? {
                present.push(path);
            }
        }
        if !present.is_empty() {
            self.crds = Some(Crds::read(self.cx.root(), &present, &POLICY_KINDS)?);
        }
        Ok(())
    }

    /// The policies pass: every policy in the sources, checked against the CRDs.
    pub fn read_policies(&mut self) -> Result<()> {
        let read = read(
            self.cx,
            &mut self.model,
            &self.sources,
            self.crds.as_ref(),
            self.namespace.as_deref(),
        )?;
        self.read.extend(read);
        if let Some(crds) = &self.crds {
            self.model.limitations.insert(format!(
                "Policies are checked against the CRDs in {} without their CEL rules (`x-kubernetes-validations`).",
                crds.paths
                    .iter()
                    .map(|path| format!("`{}`", escape(path)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Ok(())
    }

    /// The input file `name` names, when the policy set is present and the file exists.
    fn deployment_file(&self, name: &str) -> Result<Option<&'c str>> {
        let Some(path) = self.input(name) else {
            return Ok(None);
        };
        let path = text(path, &format!("inputs.{name}"))?;
        // An absent policy set gains nothing from what describes where it would run.
        Ok((self.cx.input_exists(path)? && self.present).then_some(path))
    }

    /// The agent pass: the Tetragon agent from `inputs.agentValuesPath`, and the policies its settings stop.
    pub fn add_agent(&mut self) -> Result<()> {
        if let Some(path) = self.deployment_file("agentValuesPath")? {
            agent(&mut self.model, self.cx.root(), path)?;
        }
        Ok(())
    }

    /// The kernels pass: the kernel profiles `inputs.kernelProfilesPath` describes, and what they can't load.
    pub fn add_kernels(&mut self) -> Result<()> {
        if let Some(path) = self.deployment_file("kernelProfilesPath")? {
            kernels(&mut self.model, self.cx.root(), path)?;
        }
        Ok(())
    }

    /// The workloads pass: the workloads of [`Database::workload_kinds`] in the files `inputs.workloadPaths` selects,
    /// and which policies cover them.
    pub fn add_workloads(&mut self) -> Result<()> {
        let Some(patterns) = self.input("workloadPaths") else {
            return Ok(());
        };
        let files = self.cx.files()?;
        let patterns = matching(self.cx, files, patterns, "inputs.workloadPaths", false)?;
        if patterns != json!([]) && self.present {
            let namespace = self.namespace.as_deref();
            workloads(&mut self.model, self.cx.root(), files, &patterns, namespace, &self.workload_kinds)?;
        }
        Ok(())
    }

    /// The extraction: the model's entities, hooks and subjects, its relationships, and the metadata.
    fn extraction(self) -> Value {
        let model = self.model;
        let policies = model.identities.len();
        let mut entities = model.entities;
        entities.extend(model.hooks.into_values());
        entities.extend(model.subjects.into_values());
        let mut metadata = json!({
            "engine": ENGINE,
            "policies": policies,
            "sources": self.read,
            "limitations": model.limitations.into_iter().collect::<Vec<_>>(),
        });
        if let Some(metadata) = metadata.as_object_mut() {
            metadata.extend(self.metadata);
        }
        let mut extraction = extraction(SCHEMA, entities, model.relationships, Some(metadata));
        extraction["vocabularies"] = json!([VOCABULARY]);
        extraction
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut database = Database::new(cx)?;
    for pass in &passes.0 {
        pass.run(&mut database)?;
    }
    Ok(database.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
