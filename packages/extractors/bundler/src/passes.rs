//! Passes: the steps that turn a revision's `Gemfile.lock` (or a gem's gemspec) into the extraction. [`defaults`] is the
//! `bundler-dependencies` built-in; an extension is the defaults with passes of its own put before or after a named
//! one, or one replaced.

use crate::Database;
use anyhow::{Result, bail};

/// Chooses what the extraction reads: the lockfile, or the gemspec of a gem that tracks none.
pub const PASS_FILES: &str = "files";
/// Reads the lockfile or the gemspec [`PASS_FILES`] chose.
pub const PASS_READ: &str = "read";
/// Draws the project, its gems and what depends on what.
pub const PASS_GRAPH: &str = "graph";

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

    /// Runs it over `database`. Its failure is the extraction's, as it is: a lockfile that can't be read says so.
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

/// The `bundler-dependencies` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_FILES, |database| database.find_files()),
        Pass::new(PASS_READ, |database| database.read()),
        Pass::new(PASS_GRAPH, |database| database.draw()),
    ])
}
