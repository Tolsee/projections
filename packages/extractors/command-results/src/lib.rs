//! The core of the `command-output` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: the stdout of the commands a definition names, each run in the revision's checkout, as `graph/v0`.
//!
//! The built-in is [`defaults`], a composition of named passes over [`Results`]: [`PASS_COMMANDS`] reads the commands
//! the definition names ([`Command`]), [`PASS_RUN`] runs each in order, once the invocation is trusted, and checks what
//! it prints ([`Captured`]), and [`PASS_ENTITIES`] draws an entity for each output. A team's conventions are passes of
//! its own: one after [`PASS_COMMANDS`] can add, leave out or change commands, and one after [`PASS_RUN`] can change
//! what an output's text is ([`Captured::text`]) or add to what its entity shows ([`Captured::data`]). [`main`] runs a
//! composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_command_results::{PASS_RUN, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // The team's CLI ends what it prints with blank lines that its builds vary; they aren't the change.
//!     let trimmed = Pass::new("trimmed", |results| {
//!         for captured in &mut results.captured {
//!             captured.text = format!("{}\n", captured.text.trim_end());
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_command_results::main(defaults().after(PASS_RUN, [trimmed]))
//! }
//! ```

mod passes;

pub use passes::{PASS_COMMANDS, PASS_ENTITIES, PASS_RUN, Pass, Passes, defaults};

use anyhow::{Context as _, Result, ensure};
use projections_extractor_sdk::{Context, array, execute, extraction, object, text};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::sync::LazyLock;

/// The built-in's extractor ID.
pub const EXTRACTOR: &str = "command-output";

/// The schema of its extraction.
pub const SCHEMA: &str = "graph/v0";

/// The kind of each output's entity, and its ID's prefix (`output:<id>`).
pub const KIND: &str = "output";

/// The most commands a definition may name; it must name at least one.
pub const MAX_COMMANDS: usize = 16;

/// The most a command may print, in bytes.
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;

/// What a command's ID must be: a stable name of at most 100 letters, digits, `.`, `_` and `-`, beginning with a
/// letter or digit.
pub const ID_PATTERN: &str = "^[a-zA-Z0-9][a-zA-Z0-9._-]{0,99}$";

/// The variables every command runs with, beside the extractor's standard environment and those the definition
/// grants: no color, and a terminal that can't do anything else.
pub const ENVIRONMENT: [(&str, &str); 2] = [("NO_COLOR", "1"), ("TERM", "dumb")];

/// What the extraction's metadata says its facts come from.
pub const SOURCE: &str = "CLI stdout";

/// The limitation the extraction's metadata always names.
pub const LIMITATION: &str = "Command output may depend on external state or tool versions; run in a pinned, trusted environment.";

/// How the renderer shows an output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Presentation {
    /// Proportional, wrapping text.
    Prose,
    /// Whitespace-aligned monospace text; the default.
    #[default]
    Formatted,
}

impl Presentation {
    /// The presentation `name` names, `prose` or `formatted`.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "prose" => Some(Presentation::Prose),
            "formatted" => Some(Presentation::Formatted),
            _ => None,
        }
    }

    /// Its name, as an entity's `data.presentation` records it.
    pub fn as_str(self) -> &'static str {
        match self {
            Presentation::Prose => "prose",
            Presentation::Formatted => "formatted",
        }
    }
}

/// One command the definition names (`inputs.commands[i]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Its stable ID ([`ID_PATTERN`]), which its output's entity is named by (`output:<id>`).
    pub id: String,
    pub label: String,
    pub presentation: Presentation,
    /// The program and its arguments, run without a shell: nonempty, each argument nonempty and without NULs.
    pub argv: Vec<String>,
}

impl Command {
    /// The ID of `value`, the command at `index`: [`Command::read`]'s first check.
    pub fn read_id(value: &Value, index: usize) -> Result<&str> {
        object(value, &format!("inputs.commands[{index}]"))?;
        let id = text(&value["id"], "command.id")?;
        ensure!(is_stable_id(id), "inputs.commands[{index}].id must be a stable name");
        Ok(id)
    }

    /// Reads `value`, the command at `index`: its `id`, `label`, `presentation` and `command`, in that order; the first
    /// that isn't valid is the error.
    pub fn read(value: &Value, index: usize) -> Result<Self> {
        let id = Command::read_id(value, index)?.to_owned();
        let label = text(&value["label"], "command.label")?.to_owned();
        let presentation = match value.get("presentation") {
            None => Presentation::default(),
            Some(name) => {
                let name = name.as_str().context("command.presentation must be prose or formatted")?;
                Presentation::parse(name).with_context(|| format!("inputs.commands[{index}].presentation must be prose or formatted"))?
            }
        };
        let argv = array(&value["command"], "command.command")?
            .iter()
            .map(|argument| {
                argument
                    .as_str()
                    .filter(|argument| !argument.is_empty() && !argument.contains('\0'))
                    .map(str::to_owned)
                    .context("command must be a nonempty argv array without NULs")
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(!argv.is_empty(), "command must be a nonempty argv array without NULs");
        Ok(Command {
            id,
            label,
            presentation,
            argv,
        })
    }
}

/// Whether `id` is a stable command ID ([`ID_PATTERN`]).
pub fn is_stable_id(id: &str) -> bool {
    static STABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(ID_PATTERN).expect("ID_PATTERN is a regular expression"));
    STABLE.is_match(id)
}

/// Reads `inputs.commands`: 1 to [`MAX_COMMANDS`] commands with distinct IDs, each read in order ([`Command::read`],
/// with a duplicate ID the error before the rest of its command). The first that isn't valid is the error.
pub fn read_commands(inputs: &Value) -> Result<Vec<Command>> {
    let commands = array(&inputs["commands"], "inputs.commands")?;
    ensure!(
        !commands.is_empty() && commands.len() <= MAX_COMMANDS,
        "inputs.commands must contain 1–{MAX_COMMANDS} commands"
    );
    let mut seen = BTreeSet::new();
    commands
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let id = Command::read_id(value, index)?;
            ensure!(seen.insert(id), "Duplicate command-output command ID: {id}");
            Command::read(value, index)
        })
        .collect()
}

/// Whether `c` is a control character that isn't text: a C0 control other than a tab or line break, DEL or a C1
/// control.
pub fn is_control(c: char) -> bool {
    let n = c as u32;
    (n < 32 && !matches!(n, 9 | 10 | 13)) || (127..=159).contains(&n)
}

/// Fails unless `output`, what the command `id` printed, is at most [`MAX_OUTPUT_BYTES`] of text ([`is_control`]).
pub fn check_output(id: &str, output: &str) -> Result<()> {
    ensure!(output.len() <= MAX_OUTPUT_BYTES, "Output for \"{id}\" exceeds 256 KiB");
    ensure!(
        !output.chars().any(is_control),
        "Output for \"{id}\" contains non-text control characters"
    );
    Ok(())
}

/// Runs `command` in the revision's checkout without a shell, with the extractor's standard environment, the variables
/// the definition grants and [`ENVIRONMENT`], and returns what it printed, checked ([`check_output`]). It needs trust:
/// a command that exits nonzero or can't start is an error, and its stderr is a diagnostic.
pub fn run(cx: &Context, command: &Command) -> Result<String> {
    let environment = ENVIRONMENT.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let output = execute(cx, cx.root(), command.argv.clone(), None, BTreeMap::from(environment), true)?;
    check_output(&command.id, &output)?;
    Ok(output)
}

/// What a command printed, and what its entity shows.
#[derive(Debug, Clone)]
pub struct Captured {
    pub command: Command,
    /// Its stdout, exactly; a pass of a team's own may change it.
    pub text: String,
    /// More data its entity shows, beside its text and presentation; a pass of a team's own adds to it.
    pub data: Map<String, Value>,
}

/// What passes share: the revision they run in, the commands, what each printed, and the entities and metadata they
/// draw.
pub struct Results<'c> {
    /// The extractor's context: the revision's checkout and the definition's inputs.
    pub cx: &'c Context,
    /// The commands to run, in order, by [`PASS_COMMANDS`].
    pub commands: Vec<Command>,
    /// What each command printed, in order, by [`PASS_RUN`].
    pub captured: Vec<Captured>,
    /// The extraction's entities, by [`PASS_ENTITIES`].
    pub entities: Vec<Value>,
    /// The limitations the extraction's metadata names: [`LIMITATION`], and any a pass of a team's own adds.
    pub limitations: Vec<String>,
    /// More metadata of the extraction, beside its source and limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Results<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Results {
            cx,
            commands: vec![],
            captured: vec![],
            entities: vec![],
            limitations: vec![LIMITATION.to_owned()],
            metadata: Map::new(),
        }
    }

    /// [`PASS_COMMANDS`]: reads `inputs.commands` ([`read_commands`]).
    pub fn read_commands(&mut self) -> Result<()> {
        self.commands = read_commands(&self.cx.definition()["inputs"])?;
        Ok(())
    }

    /// [`PASS_RUN`]: fails unless the invocation is trusted, then runs each command in order ([`run`]); the first that
    /// fails, or prints what isn't text, is the error, and the rest don't run.
    pub fn run_commands(&mut self) -> Result<()> {
        self.cx.require_trust()?;
        for command in &self.commands {
            let text = run(self.cx, command)?;
            self.captured.push(Captured {
                command: command.clone(),
                text,
                data: Map::new(),
            });
        }
        Ok(())
    }

    /// [`PASS_ENTITIES`]: an entity for each output, `output:<id>`, with its text, presentation and data.
    pub fn draw(&mut self) -> Result<()> {
        for captured in &self.captured {
            let Captured { command, text, data } = captured;
            let mut shown = json!({"text":text,"presentation":command.presentation.as_str()});
            for (field, value) in data {
                shown[field] = value.clone();
            }
            self.entities
                .push(json!({"id":format!("{KIND}:{}", command.id),"kind":KIND,"label":command.label,
                "data":shown,"confidence":"authoritative"}));
        }
        Ok(())
    }

    /// The extraction: the entities, and metadata naming the source and the limitations. What the commands print is
    /// what it describes, so it is always present, even when empty.
    fn extraction(self) -> Value {
        let mut metadata = self.metadata;
        metadata.insert("source".into(), json!(SOURCE));
        metadata.insert("limitations".into(), json!(self.limitations));
        let mut extraction = extraction(SCHEMA, self.entities, vec![], Some(Value::Object(metadata)));
        extraction["presence"] = json!("present");
        extraction
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut results = Results::new(cx);
    for pass in &passes.0 {
        pass.run(&mut results)?;
    }
    Ok(results.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
