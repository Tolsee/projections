//! One agentic workflow: its front matter read with gh-aw's renames applied, merged with what it imports, what it may
//! do and how it runs, and its lock's state.

use crate::capabilities::{Capabilities, permissions};
use crate::diagnostics::diagnostics;
use crate::document::{Document, split};
use crate::fields;
use crate::hash::Read;
use crate::imports::{Classes, Import, Skill, imports, skills};
use crate::lock::{Lock, finding, lock};
use crate::outputs::{SafeOutputs, outputs};
use crate::settings::{Budget, Engine, concurrency, custom, engine, limits, secrets};
use crate::triggers::{Activation, Trigger, activation, triggers};
use projections_extractor_sdk::parse_yaml;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A workflow file's name without `.md`, its label.
pub fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

/// What a markdown file under the workflow globs is.
pub enum Kind {
    /// A workflow: it has triggers.
    Workflow(Map<String, Value>),
    /// Imported by workflows (no `on`), or a redirect stub: not a workflow of its own.
    Other,
    /// Front matter that isn't valid YAML, or isn't a mapping: why.
    Invalid(String),
}

/// What `document` is: a workflow with its front matter, a file that isn't one, or one whose front matter can't be read.
pub fn classify(document: &Document) -> Kind {
    if !document.has_front {
        return Kind::Other;
    }
    match parse_yaml(&document.front, "front matter") {
        Err(error) => Kind::Invalid(format!("{error:#}")),
        Ok(Value::Object(front)) if front.contains_key("on") => Kind::Workflow(front),
        Ok(Value::Object(_) | Value::Null) => Kind::Other,
        Ok(_) => Kind::Invalid("front matter must be a mapping".to_owned()),
    }
}

/// One agentic workflow, as the passes read it: the file and its front matter ([`crate::PASS_WORKFLOWS`]), its lock
/// ([`crate::PASS_LOCKS`]), what it may do and how it runs ([`crate::PASS_CAPABILITIES`]) and its group
/// ([`crate::PASS_GROUPS`]). Its entity is drawn from these ([`crate::PASS_GRAPH`]).
#[derive(Debug, Clone)]
pub struct Workflow {
    /// The markdown file's path, relative to the project.
    pub path: String,
    /// The file split into its front matter and body.
    pub document: Document,
    /// Its front matter, gh-aw's renames applied ([`crate::migrate`]); empty when it can't be read.
    pub front: Map<String, Value>,
    /// Why its front matter can't be read, so gh-aw can't compile it: such a workflow shows only its path and why.
    pub invalid: Option<String>,
    /// `{field, now, codemod, via?}`: each renamed field it, or (with `via`) a file it imports, uses.
    pub deprecated: Vec<Value>,
    /// Every file it imports, depth first, each once ([`crate::read_imports`]).
    pub imports: Vec<Import>,
    /// Its compiled lock file and whether it is current.
    pub lock: Option<Lock>,
    /// What its agent can reach, merged with what it imports.
    pub capabilities: Capabilities,
    /// `permissions` as scope to level (`all` for `read-all` and `write-all`), `null` when it declares none.
    pub permissions: Value,
    /// What starts it, sorted by event.
    pub triggers: Vec<Trigger>,
    /// Who may start it and when it skips.
    pub activation: Activation,
    pub engine: Engine,
    /// What it may write, merged with what it imports.
    pub safe_outputs: SafeOutputs,
    /// The secrets its front matter and what it imports reference.
    pub secrets: BTreeSet<String>,
    /// The skills it installs.
    pub skills: Vec<Skill>,
    /// Its budgets ([`crate::limits`]), by extraction name.
    pub limits: BTreeMap<String, Budget>,
    /// Custom jobs by name, and how many custom steps run where ([`crate::custom`]).
    pub custom: Value,
    /// The concurrency group, as written.
    pub concurrency: Value,
    /// Whether it runs in strict mode, gh-aw's default.
    pub strict: bool,
    /// The fields gh-aw doesn't know, as dotted paths; one an import declares is prefixed with its path and a colon.
    pub unrecognized: Vec<String>,
    /// `{field, value, via?}`: each unknown field's value.
    pub unrecognized_values: Vec<Value>,
    /// Its findings ([`crate::finding`]), after its lock's: unknown and renamed fields, or why it can't be read; a pass
    /// of a team's own adds to them.
    pub findings: Vec<Value>,
    /// Its group ([`crate::read_groups`]), when it has one.
    pub group: Option<String>,
    /// More data its entity shows; a pass of a team's own adds to it.
    pub data: Map<String, Value>,
}

impl Workflow {
    /// A workflow at `path` read from `document`, before anything is derived from its front matter.
    pub fn new(path: &str, document: Document) -> Self {
        Workflow {
            path: path.to_owned(),
            document,
            front: Map::new(),
            invalid: None,
            deprecated: vec![],
            imports: vec![],
            lock: None,
            capabilities: Capabilities::default(),
            permissions: Value::Null,
            triggers: vec![],
            activation: Activation::default(),
            engine: Engine::default(),
            safe_outputs: SafeOutputs::default(),
            secrets: BTreeSet::new(),
            skills: vec![],
            limits: BTreeMap::new(),
            custom: Value::Null,
            concurrency: Value::Null,
            strict: true,
            unrecognized: vec![],
            unrecognized_values: vec![],
            findings: vec![],
            group: None,
            data: Map::new(),
        }
    }

    /// A workflow at `path` whose front matter can't be read, and why.
    pub fn invalid(path: &str, document: Document, reason: &str) -> Self {
        let mut workflow = Workflow::new(path, document);
        let message = format!(
            "Its front matter can't be read, so gh-aw can't compile it: {}",
            reason.replace('`', "'")
        );
        workflow.findings.push(finding("invalid", message));
        workflow.invalid = Some(reason.to_owned());
        workflow
    }

    /// The workflow in the file at `path` with `content`, its front matter's renames applied and its imports read
    /// with `read`, each with its `classes`; `None` for a file that isn't a workflow (no `on`).
    pub fn read(path: &str, content: &str, classes: &Classes, read: Read) -> Option<Self> {
        let document = match split(content) {
            Ok(document) => document,
            Err(error) => return Some(Workflow::invalid(path, Document::default(), &error.to_string())),
        };
        match classify(&document) {
            Kind::Workflow(mut front) => {
                let mut workflow = Workflow::new(path, document);
                workflow.deprecated = fields::migrate(&mut front);
                workflow.imports = imports(path, &front, classes, read);
                workflow.front = front;
                Some(workflow)
            }
            Kind::Invalid(reason) => Some(Workflow::invalid(path, document, &reason)),
            Kind::Other => None,
        }
    }

    /// Its label: the file's name without `.md`.
    pub fn label(&self) -> &str {
        stem(&self.path)
    }

    /// Its front matter's `name` or `description`, when it is text.
    pub fn text(&self, field: &str) -> Option<&str> {
        self.front.get(field).and_then(Value::as_str)
    }

    /// The front matter of each import read, with the import's path as written.
    pub fn imported_fronts(&self) -> Vec<(String, Map<String, Value>)> {
        self.imports
            .iter()
            .filter_map(|import| Some((import.path.clone(), import.front.clone()?)))
            .collect()
    }

    /// Checks its lock with `read` ([`crate::check_lock`]): `inlined-imports` and `on.stale-check: full` decide what
    /// counts.
    pub fn check_lock(&mut self, read: Read) {
        if self.invalid.is_some() {
            return;
        }
        let on = self.front.get("on");
        let full_check = on.and_then(|on| on.get("stale-check")).is_some_and(|check| check == "full");
        let inlined = self.front.get("inlined-imports") == Some(&Value::Bool(true));
        self.lock = Some(lock(&self.path, &self.document, inlined, full_check, read));
    }

    /// Derives what it may do and how it runs from its front matter and what it imports, and what gh-aw would say
    /// about their fields; its skills take their `classes`.
    pub fn describe(&mut self, classes: &Classes) {
        if self.invalid.is_some() {
            return;
        }
        let fronts = self.imported_fronts();
        let mut capabilities = Capabilities::default();
        capabilities.add(&self.front, None);
        let mut found = BTreeSet::new();
        secrets(&Value::Object(self.front.clone()), &mut found);
        for (via, imported) in &fronts {
            capabilities.add(imported, Some(via));
            secrets(&Value::Object(imported.clone()), &mut found);
        }
        self.capabilities = capabilities.finish();
        self.secrets = found;
        let (front, on) = (&self.front, self.front.get("on"));
        self.triggers = triggers(on);
        self.activation = activation(on);
        self.permissions = permissions(front.get("permissions"));
        self.engine = engine(front);
        self.safe_outputs = outputs(front, &fronts);
        self.skills = skills(front, classes);
        self.limits = limits(front);
        self.custom = custom(front);
        self.concurrency = concurrency(front);
        self.strict = front.get("strict") != Some(&Value::Bool(false));
        let diagnostics = diagnostics(&self.front, &self.imports, &mut self.deprecated);
        self.unrecognized = diagnostics.fields;
        self.unrecognized_values = diagnostics.values;
        self.findings.extend(diagnostics.findings);
    }

    /// The workflows it starts through its `dispatch-workflow` and `call-workflow` safe outputs, by name.
    pub fn dispatched(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .safe_outputs
            .handlers
            .iter()
            .filter(|handler| matches!(handler.kind.as_str(), "dispatch-workflow" | "call-workflow"))
            .flat_map(|handler| handler.workflows())
            .map(|name| name.trim_end_matches(".md").trim_end_matches(".lock.yml").to_owned())
            .collect();
        names.sort();
        names.dedup();
        names
    }
}
