//! Passes: the steps that turn a revision's Xcode projects into the extraction. [`defaults`] is the `xcode-modules`
//! built-in; an extension is the defaults with passes of its own put before or after a named one, or one replaced.

use crate::Xcode;
use anyhow::{Result, bail};

/// Reads the inputs and each `.xcodeproj` ([`Xcode::options`], [`Xcode::projects`]).
pub const PASS_PROJECTS: &str = "projects";
/// Finds each target with its module, the targets it depends on and links, the package products it uses and what its
/// sources import ([`Xcode::targets`]).
pub const PASS_TARGETS: &str = "targets";
/// Reads each project's `Package.resolved` and merges their pins ([`Xcode::pins`], [`Xcode::conflicts`]).
pub const PASS_PINS: &str = "pins";
/// Draws the targets and packages, each package the projects pin differently with each project's pin
/// ([`Xcode::graph`]).
pub const PASS_GRAPH: &str = "graph";
/// Says what the extraction couldn't read ([`Xcode::limitations`]): imports read from text, sources the revision lacks
/// and local packages outside the repository.
pub const PASS_LIMITATIONS: &str = "limitations";

/// How a pass runs.
type Run = dyn Fn(&mut Xcode) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Xcode) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `xcode`. Its failure is the extraction's, as it is: an input that isn't valid says so.
    pub(crate) fn run(&self, xcode: &mut Xcode) -> Result<()> {
        (self.run)(xcode)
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

/// The `xcode-modules` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_PROJECTS, |xcode| xcode.read_projects()),
        Pass::new(PASS_TARGETS, |xcode| xcode.find_targets()),
        Pass::new(PASS_PINS, |xcode| xcode.read_pins()),
        Pass::new(PASS_GRAPH, |xcode| xcode.draw()),
        Pass::new(PASS_LIMITATIONS, |xcode| xcode.note_limitations()),
    ])
}
