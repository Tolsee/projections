//! Passes: the steps that turn the commands a definition names into the extraction. [`defaults`] is the
//! `command-output` built-in; an extension is the defaults with passes of its own put before or after a named one, or
//! one replaced.

use crate::Results;
use anyhow::{Result, bail};

/// Reads the commands the definition names ([`Results::commands`]).
pub const PASS_COMMANDS: &str = "commands";
/// Runs each command in order, once trusted, capturing and checking its stdout ([`Results::captured`]).
pub const PASS_RUN: &str = "run";
/// Draws an entity for each output ([`Results::entities`]).
pub const PASS_ENTITIES: &str = "entities";

/// How a pass runs.
type Run = dyn Fn(&mut Results) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Results) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `results`. Its failure is the extraction's, as it is: an input that isn't valid says so.
    pub(crate) fn run(&self, results: &mut Results) -> Result<()> {
        (self.run)(results)
    }
}

/// An ordered composition.
#[derive(Default)]
pub struct Passes(pub Vec<Pass>);

impl Passes {
    fn index(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|pass| pass.name == name)
    }

    /// A pass that fails the composition before any other runs: it was to put a pass `place` (before, after, …) one
    /// named `name` it lacks, so no command runs and no other pass's failure comes first.
    fn missing(mut self, place: &str, name: &str) -> Self {
        let names: Vec<String> = self.0.iter().map(|pass| pass.name.clone()).collect();
        let (place, name) = (place.to_owned(), name.to_owned());
        self.0.insert(
            0,
            Pass::new(&format!("missing {name}"), move |_| {
                bail!(
                    "the composition was to run a pass {place} `{name}`, which it doesn't have; its passes are {}",
                    names.join(", ")
                )
            }),
        );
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

/// The `command-output` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_COMMANDS, |results| results.read_commands()),
        Pass::new(PASS_RUN, |results| results.run_commands()),
        Pass::new(PASS_ENTITIES, |results| results.draw()),
    ])
}
