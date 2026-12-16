//! Passes: the steps that turn a revision's what-if result into the extraction. [`defaults`] is the `azure-what-if`
//! built-in; an extension is the defaults with passes of its own put before or after a named one, or one replaced.

use crate::Database;
use anyhow::{Result, bail};

/// Reads the what-if result and the compiled template (`inputs.whatIfJsonPath`, or `az` with trust).
pub const PASS_WHAT_IF: &str = "what-if";
/// Lists the resources the deployment leaves, each with its change and safe values, and those it deletes.
pub const PASS_RESOURCES: &str = "resources";
/// Draws each resource inside its nearest listed ancestor, else its resource group.
pub const PASS_CONTAINMENT: &str = "containment";
/// Finds the references between resources from the resource IDs in their payloads.
pub const PASS_REFERENCES: &str = "references";
/// Marks the references the compiled template's `dependsOn` declares, and adds the dependencies it declares alone.
pub const PASS_DEPENDENCIES: &str = "dependencies";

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

/// The `azure-what-if` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_WHAT_IF, |database| database.read_what_if()),
        Pass::new(PASS_RESOURCES, |database| database.list_resources()),
        Pass::new(PASS_CONTAINMENT, |database| database.contain()),
        Pass::new(PASS_REFERENCES, |database| database.find_references()),
        Pass::new(PASS_DEPENDENCIES, |database| database.add_dependencies()),
    ])
}
