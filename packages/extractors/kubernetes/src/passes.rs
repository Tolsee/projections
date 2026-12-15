//! The passes themselves ([`Pass`], [`Passes`]) and [`defaults`], the `kubernetes-resources` built-in.

use crate::cluster::Cluster;
use crate::references;
use anyhow::{Result, bail};

/// Puts each namespace around the objects in it.
pub const PASS_NAMESPACES: &str = "namespaces";
/// Refers each Ingress to its Services and Secrets, and each Service to the workloads it selects.
pub const PASS_NETWORKING: &str = "networking";
/// Refers each workload to the ConfigMaps, Secrets, volume claims and ServiceAccount its pods run with.
pub const PASS_WORKLOADS: &str = "workloads";
/// Refers each HorizontalPodAutoscaler to what it scales.
pub const PASS_SCALING: &str = "scaling";
/// Refers each role binding to its role and ServiceAccounts.
pub const PASS_ACCESS: &str = "access";

/// How a pass runs.
type Run = dyn Fn(&mut Cluster) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Cluster) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `cluster`. Its failure is the extraction's, as it is.
    pub(crate) fn run(&self, cluster: &mut Cluster) -> Result<()> {
        (self.run)(cluster)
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

/// A pass named `name` that runs one of the built-in's readers of references.
fn reader(name: &str, read: fn(&mut Cluster)) -> Pass {
    Pass::new(name, move |cluster| {
        read(cluster);
        Ok(())
    })
}

/// The `kubernetes-resources` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        reader(PASS_NAMESPACES, references::namespaces),
        reader(PASS_NETWORKING, references::networking),
        reader(PASS_WORKLOADS, references::workloads),
        reader(PASS_SCALING, references::scaling),
        reader(PASS_ACCESS, references::access),
    ])
}
