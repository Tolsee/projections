//! Passes: the steps that turn a revision's files into the extraction. [`defaults`] is the `repository-map` built-in;
//! an extension is the defaults with passes of its own put before or after a named one, or one replaced.

use crate::Layout;
use anyhow::{Result, bail};

/// Reads the definition's inputs and entity limit ([`Layout::options`]).
pub const PASS_OPTIONS: &str = "options";
/// Selects the files to map, each with its size and whether it's a symlink ([`Layout::files`]).
pub const PASS_FILES: &str = "files";
/// Counts each text file's lines, when `inputs.lines` asks ([`crate::File::lines`]).
pub const PASS_LINES: &str = "lines";
/// Draws the directories and files, each inside its parent ([`Layout::entities`], [`Layout::relationships`]).
pub const PASS_TREE: &str = "tree";

/// How a pass runs.
type Run = dyn Fn(&mut Layout) -> Result<()>;

/// One named step of a composition.
pub struct Pass {
    pub name: String,
    run: Box<Run>,
}

impl Pass {
    /// A pass named `name` that runs `run`.
    pub fn new(name: &str, run: impl Fn(&mut Layout) -> Result<()> + 'static) -> Self {
        Pass {
            name: name.to_owned(),
            run: Box::new(run),
        }
    }

    /// Runs it over `layout`. Its failure is the extraction's, as it is: an input that isn't valid says so.
    pub(crate) fn run(&self, layout: &mut Layout) -> Result<()> {
        (self.run)(layout)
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

/// The `repository-map` built-in: its passes, in order.
pub fn defaults() -> Passes {
    Passes(vec![
        Pass::new(PASS_OPTIONS, |layout| layout.read_options()),
        Pass::new(PASS_FILES, |layout| layout.select_files()),
        Pass::new(PASS_LINES, |layout| layout.count_lines()),
        Pass::new(PASS_TREE, |layout| layout.draw()),
    ])
}
