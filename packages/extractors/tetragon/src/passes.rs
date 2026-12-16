//! Passes: the steps that turn a revision's manifests into the extraction. [`defaults`] is the `tetragon-policies`
//! built-in; an extension is the defaults with passes of its own put before or after a named one, or one replaced.

use crate::Database;
use anyhow::{Result, bail};

/// Finds the manifests to read: rendered ones, a chart or kustomization rendered with trust, or the YAML files that
/// mention `TracingPolicy`.
pub const PASS_SOURCES: &str = "sources";
/// Reads the policy CRDs `inputs.crdPath` names, which policies are checked against.
pub const PASS_CRDS: &str = "crds";
/// Reads every policy in the manifests into the model: its hooks, selectors, effects and the workloads it applies to.
pub const PASS_POLICIES: &str = "policies";
/// Adds the Tetragon agent from its Helm values (`inputs.agentValuesPath`), and the policies its settings stop.
pub const PASS_AGENT: &str = "agent";
/// Adds the kernel profiles of the nodes (`inputs.kernelProfilesPath`), and what in the policies they can't load.
pub const PASS_KERNELS: &str = "kernels";
/// Adds the repository's workloads (`inputs.workloadPaths`), and which policies cover them.
pub const PASS_WORKLOADS: &str = "workloads";

/// How a pass runs.
type Run = dyn Fn(&mut Database) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Database) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `database`. Its failure is the extraction's, as it is: an option that isn't valid says so.
    pub(crate) fn run(&self, database: &mut Database) -> Result<()> {
        (self.run)(database)
    }
}

/// An ordered composition.
#[derive(Default)]
pub struct Passes(pub Vec<Pass>);

impl Passes {
    fn index(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|pass| pass.name == name)
    }

    /// A pass that fails the composition: it was to put a pass `place` (before, after, …) one named `name` it lacks.
    fn missing(mut self, place: &str, name: &str) -> Self {
        let names: Vec<String> = self.0.iter().map(|pass| pass.name.clone()).collect();
        let (place, name) = (place.to_owned(), name.to_owned());
        self.0.push(Pass::new(&format!("missing {name}"), move |_| {
            bail!(
                "the composition was to run a pass {place} `{name}`, which it doesn't have; its passes are {}",
                names.join(", ")
            )
        }));
        self
    }

    /// These passes with `add` inserted before the one named `name`. Without one, the composition fails when it runs,
    /// naming the passes it has.
    pub fn before(mut self, name: &str, add: impl IntoIterator<Item = Pass>) -> Self {
        let Some(at) = self.index(name) else {
            return self.missing("before", name);
        };
        self.0.splice(at..at, add);
        self
    }

    /// These passes with `add` inserted after the one named `name`. Without one, the composition fails when it runs.
    pub fn after(mut self, name: &str, add: impl IntoIterator<Item = Pass>) -> Self {
        let Some(at) = self.index(name) else {
            return self.missing("after", name);
        };
        self.0.splice(at + 1..at + 1, add);
        self
    }

    /// These passes with the one named `name` replaced by `with`. Without one, the composition fails when it runs.
    pub fn replace(mut self, name: &str, with: Pass) -> Self {
        let Some(at) = self.index(name) else {
            return self.missing("in place of", name);
        };
        self.0[at] = with;
        self
    }

    /// These passes without the one named `name`. Without one, the composition fails when it runs.
    pub fn without(mut self, name: &str) -> Self {
        let Some(at) = self.index(name) else {
            return self.missing("without", name);
        };
        self.0.remove(at);
        self
    }
}

/// The `tetragon-policies` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_SOURCES, |database| database.find_sources()),
        Pass::new(PASS_CRDS, |database| database.read_crds()),
        Pass::new(PASS_POLICIES, |database| database.read_policies()),
        Pass::new(PASS_AGENT, |database| database.add_agent()),
        Pass::new(PASS_KERNELS, |database| database.add_kernels()),
        Pass::new(PASS_WORKLOADS, |database| database.add_workloads()),
    ])
}
