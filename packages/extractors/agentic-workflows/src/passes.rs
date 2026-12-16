//! Passes: the steps that turn a revision's agentic workflows into the extraction. [`defaults`] is the
//! `github-agentic-workflows` built-in; an extension is the defaults with passes of its own put before or after a named
//! one, or one replaced.

use crate::Workflows;
use anyhow::{Result, bail};

/// Reads `inputs.classes` ([`Workflows::classes`]) and finds the workflow files `inputs.paths` and `inputs.exclude`
/// select ([`Workflows::files`]).
pub const PASS_FILES: &str = "files";
/// Reads each workflow file: its front matter, gh-aw's renames applied, and every file it imports
/// ([`Workflows::workflows`]).
pub const PASS_WORKFLOWS: &str = "workflows";
/// Checks each workflow's compiled lock file ([`crate::Workflow::lock`]).
pub const PASS_LOCKS: &str = "locks";
/// Derives what each workflow may do and how it runs: capabilities, permissions, triggers, safe outputs, engine,
/// budgets, secrets, skills, and the fields gh-aw doesn't know or has renamed.
pub const PASS_CAPABILITIES: &str = "capabilities";
/// Puts workflows in the groups `inputs.groups` declares ([`crate::Workflow::group`]).
pub const PASS_GROUPS: &str = "groups";
/// Draws each workflow and group, the workflows each one dispatches, and what each group contains.
pub const PASS_GRAPH: &str = "graph";

/// How a pass runs.
type Run = dyn Fn(&mut Workflows) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Workflows) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `workflows`. Its failure is the extraction's, as it is: an input that isn't valid says so.
    pub(crate) fn run(&self, workflows: &mut Workflows) -> Result<()> {
        (self.run)(workflows)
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

/// The `github-agentic-workflows` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_FILES, |workflows| workflows.find_files()),
        Pass::new(PASS_WORKFLOWS, |workflows| workflows.read_workflows()),
        Pass::new(PASS_LOCKS, |workflows| workflows.check_locks()),
        Pass::new(PASS_CAPABILITIES, |workflows| workflows.derive_capabilities()),
        Pass::new(PASS_GROUPS, |workflows| workflows.group()),
        Pass::new(PASS_GRAPH, |workflows| workflows.draw()),
    ])
}
