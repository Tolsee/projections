//! Passes: the steps that turn a revision's `go.mod` into the extraction. [`defaults`] is the `go-dependencies`
//! built-in; an extension is the defaults with passes of its own put before or after a named
//! one, or one replaced.

use crate::Modules;
use anyhow::{Result, bail};

/// Reads `inputs.module`'s `go.mod` ([`Modules::gomod`]).
pub const PASS_MANIFEST: &str = "manifest";
/// Lists each module the `go.mod` requires once, with the replacement that applies to it ([`Modules::requirements`]).
pub const PASS_REQUIREMENTS: &str = "requirements";
/// Draws the module and each module it requires.
pub const PASS_GRAPH: &str = "graph";

/// How a pass runs.
type Run = dyn Fn(&mut Modules) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Modules) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `modules`. Its failure is the extraction's, as it is: an input that isn't valid says so.
    pub(crate) fn run(&self, modules: &mut Modules) -> Result<()> {
        (self.run)(modules)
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

/// The `go-dependencies` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_MANIFEST, |modules| modules.read_manifest()),
        Pass::new(PASS_REQUIREMENTS, |modules| modules.list_requirements()),
        Pass::new(PASS_GRAPH, |modules| modules.draw()),
    ])
}
