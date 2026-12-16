//! Running extractors.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use super::{Captured, Prepared, Runner, container::ContainerRun, document::Origin, placement::Placement, revision::Revision};
use crate::{artifact, extractors};

impl Runner {
    /// A projection's definition at `program_reference` (its components, digest
    /// and comparator file) ready to extract any number of revisions with.
    pub fn prepare(&self, id: &str, program_reference: &str) -> Result<Prepared> {
        let program = self.capture(program_reference)?;
        let definition = self.definition(&program, id)?;
        self.require_trust(&definition, super::TrustRequired::Each)?;
        let digest = self.definition_digest(&definition, &program)?;
        let rules = self.comparator_bytes(&definition, &program)?;
        Ok(Prepared {
            program,
            definition,
            digest,
            rules,
        })
    }

    /// The prepare steps `prepared` needs that this run skips, since they run repository code and it isn't trusted:
    /// a sweep skips such a projection, as it does one whose extractor runs repository code, rather than extract every
    /// revision without what they prepare.
    pub fn skipped_preparation(&self, prepared: &Prepared) -> Result<Vec<String>> {
        self.skipped_steps(&prepared.program, &prepared.definition, self.files_only(&prepared.definition))
    }

    /// Whether `definition`'s built-in extractor only reads the revision's files, served from Git objects, with no
    /// container to run in: it needs nothing prepared.
    fn files_only(&self, definition: &Value) -> bool {
        self.isolation.is_none()
            && definition["extractor"]
                .as_str()
                .is_some_and(|id| extractors::reads_files_only(id, &definition["inputs"]))
    }

    /// A revision materialized once, to extract several projections from.
    pub fn captured(&self, reference: &str) -> Result<Captured> {
        Ok(Captured(self.capture(reference)?))
    }

    /// Extracts a captured revision with a prepared definition.
    pub fn extract_captured(&self, captured: &Captured, prepared: &Prepared) -> Result<Value> {
        self.extract(&captured.0, &prepared.definition, &prepared.program)
    }

    /// Runs `definition`, taken from `program`, against the examined revision,
    /// in the cheapest trustworthy place ([`Runner::place`]). Component
    /// programs come from the definition's revision while
    /// `request.repository.root` names the examined revision's directory.
    pub(super) fn extract(&self, examined: &Revision, definition: &Value, program: &Revision) -> Result<Value> {
        self.require_trust(definition, super::TrustRequired::One)?;
        // A proposal `program` doesn't define itself is the working tree's: its environment, and so its prepare steps,
        // and everything it builds on (an upstream extraction, CI's extraction it may reuse) come from there.
        let working = self.proposal_program(program, definition)?;
        let program = working.as_ref().unwrap_or(program);
        // Digesting checks the definition's sources before anything runs.
        let definition_digest = self.definition_digest(definition, program)?;
        *self.current.lock().expect("revision lock") = examined.repository.clone();
        let files_only = self.files_only(definition);
        // A toolchain's run on the working tree also depends on ignored files
        // (installed dependencies, generated code) its identity can't see.
        // An observed extraction is never reused silently.
        let observed = determinism(definition) == projections_extractor_sdk::Determinism::Observed;
        // Nor is one reading files the examined tree doesn't hold: build outputs, or a program run from a relative path.
        let outside = super::executables::reads_outside_the_tree(definition, |path| examined.is_regular(path));
        // Nor is a run that skips its prepare steps, for want of --trust.
        let skips = self.skips_preparation(program, definition, files_only)?;
        let key = (self.cache.is_some() && !observed && !outside && !skips && (files_only || examined.is_commit()))
            .then(|| self.cache_key(examined, program, definition, &definition_digest, files_only))
            .transpose()?;
        // A commit's official extraction is the run its CI published: it comes
        // first, then this machine's cache. CI ran it with the commit's own
        // environment file, so it doesn't stand for a run with another one.
        let mut unprojected = None;
        if examined.is_commit() && self.same_environment(examined, program)? {
            match self.artifacts.find(
                self,
                examined.repository["commit"].as_str().unwrap_or_default(),
                definition["id"].as_str().unwrap_or_default(),
                &definition_digest,
            )? {
                crate::ci_artifacts::Lookup::Found(mut document) => {
                    Self::restamp(&mut document, examined, definition);
                    // Restamped with this definition, whose configuration may differ from the one CI recorded.
                    self.rerecord_configuration(&mut document, examined, definition)?;
                    let document = artifact::validate_extraction(&document)?;
                    // Not cached: whether CI's extraction is official depends on the
                    // artifact policy, which is checked again on every run.
                    self.harvest(definition, &document, crate::generation_store::Source::Ci);
                    return Ok(document);
                }
                // Why CI hasn't projected it, said whether it is extracted here instead or that fails too.
                crate::ci_artifacts::Lookup::Missing(reason) => unprojected = reason,
            }
        }
        let document = self.extract_here(examined, definition, program, definition_digest, key, files_only);
        match (&unprojected, document) {
            (Some(reason), Ok(document)) => {
                self.artifacts.extracted_instead(reason);
                Ok(document)
            }
            (Some(reason), Err(error)) => Err(error.context(reason.clone())),
            (None, document) => document,
        }
    }

    /// [`Runner::extract`] once CI's artifacts had no extraction: from the
    /// persistent cache under `key`, else by running the extractor.
    fn extract_here(
        &self,
        examined: &Revision,
        definition: &Value,
        program: &Revision,
        definition_digest: String,
        key: Option<String>,
        files_only: bool,
    ) -> Result<Value> {
        if let Some(key) = &key
            && let Some(mut document) = self.cached(key, examined, definition, &definition_digest)
        {
            self.record_producer(&mut document["provenance"], examined, definition)?;
            let document = artifact::validate_extraction(&document)?;
            self.harvest(definition, &document, crate::generation_store::Source::Local);
            return Ok(document);
        }
        // Upstream extractions run (or come from the cache) before this extractor is placed.
        let (upstream, upstream_runs) = self.upstream_runs(examined, definition, program)?;
        let mut placement = self.place(examined, program, definition, files_only)?;
        placement.build_outputs = self
            .build_outputs(examined, definition, &mut placement)
            .map_err(|error| super::unprepared::explain(placement.unprepared.as_deref(), error))?;
        let argv = self.extractor_argv(definition, program, &placement)?;
        let store = self.generation_store(definition);
        // The snapshot file lives until the extractor has finished.
        let snapshot = match (&store, self.regenerate) {
            (Some(store), false) => store.snapshot_file().unwrap_or(None),
            _ => None,
        };
        let mut request = self.placed_request(definition, &placement);
        if let Some(upstream) = upstream {
            request["upstream"] = upstream;
        }
        if let Some(snapshot) = &snapshot {
            request["generations"] = json!({"file": snapshot.path()});
        }
        let (extraction, warnings) = self
            .run_request_warned(definition, &argv, request, &placement)
            .map_err(|error| super::reasons::with_circumstance(self.circumstance(placement.borrowed.as_deref(), &error).as_deref(), error))
            .map_err(|error| super::unprepared::explain(placement.unprepared.as_deref(), error))?;
        // What the extractor warned about without failing, among the extraction's limitations.
        placement.limitations.extend(warnings.iter().map(super::limits::warned));
        drop(snapshot);
        self.label_changed_inputs(definition, &mut placement, &upstream_runs)?;
        let mut document = self.extraction_document(
            examined,
            program,
            definition,
            definition_digest,
            extraction,
            Origin::Ran(&placement),
        )?;
        if let Some(store) = &store {
            document = record_generations(store, &placement, document)?;
        }
        if placement.cacheable()
            && !super::freshness::upstream_approximate(&upstream_runs)
            && let (Some(key), Some(cache)) = (&key, &self.cache)
        {
            // A cache that can't be written never fails the extraction.
            let _ = cache.put(key, &document);
        }
        Ok(document)
    }

    /// The extractor's argv: a built-in extractor's command, or the
    /// definition's, its program resolved in the definition's project at the
    /// placement's definition revision.
    pub(super) fn extractor_argv(&self, definition: &Value, program: &Revision, placement: &Placement) -> Result<Vec<String>> {
        Ok(match definition["extractor"].as_str() {
            Some(builtin) => {
                ensure!(
                    self.isolation.is_none(),
                    "Container mode supports repository-owned executable extractors, not installed built-in extractors"
                );
                extractors::command(self, builtin)?
            }
            None => {
                let mut argv: Vec<String> = definition["extractor"]["command"]
                    .as_array()
                    .context("Missing extractor argv")?
                    .iter()
                    .map(|value| value.as_str().map(str::to_owned).context("Invalid extractor argv"))
                    .collect::<Result<_>>()?;
                if !Path::new(&argv[0]).is_absolute() && argv[0].contains('/') {
                    let resolved = crate::project::resolve(&argv[0])
                        .with_context(|| format!("Extractor program {} leaves the repository", argv[0]))?;
                    program.require_materialized(&resolved, "Extractor program")?;
                    if self.isolation.is_none() {
                        argv[0] = placement.cwd.join(&resolved).to_string_lossy().into_owned();
                    }
                }
                argv
            }
        })
    }

    /// The projection's generation store, when the repository has a cache
    /// directory. Each project's projections have their own.
    pub(super) fn generation_store(&self, definition: &Value) -> Option<crate::generation_store::GenerationStore> {
        let base = self.cache_base().ok()?;
        let common = self.common_directory().ok()?;
        let id = definition["id"].as_str()?;
        let project = crate::project::prefix();
        let key = if project.is_empty() {
            id.to_owned()
        } else {
            format!("{project}\0{id}")
        };
        Some(crate::generation_store::GenerationStore::open_in(&base, &common, &key))
    }

    /// Records a validated extraction's generated values in the projection's
    /// generation store. A store that can't be written never fails anything.
    fn harvest(&self, definition: &Value, document: &Value, source: crate::generation_store::Source) {
        if projections_engine::volatility::generated_values(&document["extraction"]).is_empty() {
            return;
        }
        if let Some(store) = self.generation_store(definition) {
            let _ = store.harvest(&document["extraction"], source);
        }
    }

    /// The request for an extractor placed by [`Runner::place`].
    pub(super) fn placed_request(&self, definition: &Value, placement: &Placement) -> Value {
        let revision = self.current.lock().expect("revision lock").clone();
        let mut repository = json!({"mode": placement.mode, "revision": revision, "project": crate::project::prefix()});
        if let Some(root) = &placement.root {
            repository["root"] = json!(root);
        }
        if let Some((directory, tree)) = &placement.git {
            repository["git"] = json!({"directory": directory, "tree": tree});
        }
        if let Some(checkout) = &placement.checkout
            && let Ok(checkout) = projections_extractor_sdk::canonical(checkout)
        {
            repository["checkout"] = json!(checkout);
        }
        if let Some(scope) = &placement.scope {
            repository["scope"] = json!(super::scope::with_outputs(scope, &placement.build_outputs));
        }
        placement.describe_files(&mut repository);
        json!({"protocolVersion":0,"projection":{"id":definition["id"],"definition":definition},
            "repository":repository,
            "capabilities":{"trusted":self.trust,"network":definition["execution"]["network"]==true}})
    }

    /// Runs an extractor command on the examined revision `root` with the
    /// definition's project in its revision `program` as its working directory,
    /// exactly as the public extractor protocol describes, and returns its
    /// decoded extraction.
    /// Built-in and custom extractors share this path.
    pub fn run_extractor(&self, definition: &Value, argv: &[String], root: &Path, program: &Path) -> Result<Value> {
        let request = self.extractor_request(definition, root);
        Ok(self.run_request_in(definition, argv, request, root, program)?.0)
    }

    /// Runs an extractor placed by [`Runner::place`] with its request.
    pub(super) fn run_request(&self, definition: &Value, argv: &[String], request: Value, placement: &Placement) -> Result<Value> {
        Ok(self.run_request_warned(definition, argv, request, placement)?.0)
    }

    /// [`Runner::run_request`], with the warnings the extractor reported.
    fn run_request_warned(
        &self,
        definition: &Value,
        argv: &[String],
        request: Value,
        placement: &Placement,
    ) -> Result<(Value, Vec<projections_extractor_sdk::Diagnostic>)> {
        let root = placement.root.clone().unwrap_or_else(|| placement.cwd.clone());
        self.run_request_in(definition, argv, request, &root, &placement.cwd)
    }

    pub(super) fn run_attempt(
        &self,
        definition: &Value,
        argv: &[String],
        request: Value,
        root: &Path,
        program: &Path,
        overrides: std::collections::BTreeMap<String, String>,
    ) -> Result<(Value, Vec<projections_extractor_sdk::Diagnostic>)> {
        let names: Vec<String> = definition["execution"]["environment"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|value| value.as_str().map(str::to_owned).context("Invalid environment name"))
                    .collect()
            })
            .transpose()?
            .unwrap_or_default();
        let mut environment = self.environment(&names)?;
        // Set by the runner for this run only, such as reading apart (`super::apart`).
        environment.extend(overrides);
        // An extractor reading the revision from Git objects runs Git itself.
        if request["repository"]["git"].is_object() && self.isolation.is_none() {
            Self::add_git_installation(&mut environment);
        }
        // A custom extractor finds the `projections` Python module and, run with
        // `node`, `@githubnext/projections-sdk/extractor`; built-ins run their own
        // helpers, beside code that may have a `projections` of its own.
        let custom = !definition["extractor"].is_string();
        let python = custom.then(|| self.python_module()).flatten();
        let node = (custom && argv.first().is_some_and(|program| program == "node"))
            .then(|| self.node_module())
            .flatten();
        let timeout = timeout_ms(definition);
        // Stdout is the extraction, bounded by the definition; stderr is never a
        // failure, its end kept and the rest written to this run's log.
        let log = super::limits::extraction_log(self, definition);
        let bounds = super::process::Bounds {
            stdout: usize::try_from(super::limits::output_bytes(definition)).unwrap_or(usize::MAX),
            drain: usize::try_from(super::limits::MAX_OUTPUT_BYTES).unwrap_or(usize::MAX),
            log: log.as_deref(),
        };
        let output = if let Some((engine, image)) = &self.isolation {
            self.run_container(
                engine,
                image,
                ContainerRun {
                    argv,
                    root,
                    program,
                    project: crate::project::prefix(),
                    request: &request,
                    timeout,
                    environment: &environment,
                    selected: &names,
                    python: python.as_deref(),
                    node: node.as_deref(),
                    bounds,
                },
            )
            .map_err(|error| super::limits::output_advice(definition, error))
            .map_err(|error| self.timeout_advice(definition, error))?
        } else {
            if let Some(directory) = python.as_deref().and_then(Path::to_str) {
                crate::python::prepend(&mut environment, directory, crate::python::SEPARATOR);
            }
            let preloaded;
            let argv = match node.as_deref().and_then(Path::to_str) {
                Some(directory) => {
                    preloaded = crate::node::preload(argv, directory, std::path::MAIN_SEPARATOR);
                    &preloaded[..]
                }
                None => argv,
            };
            let directory = crate::project::directory(program);
            let parent = super::temporary::parent(&environment);
            // Removed once the extractor has ended, however it ended.
            let _temporary = super::temporary::Temporary::within(&parent, &mut environment);
            // Toolchains build into Projections' own caches, never the user's.
            let _caches = crate::toolchain_caches::Lease::acquire(self.cache_base().ok().as_deref(), &mut environment);
            self.run_bounded(
                argv,
                &directory,
                Some(&serde_json::to_string(&request)?),
                timeout,
                &environment,
                &bounds,
            )
            .map_err(|error| super::limits::output_advice(definition, error))
            .map_err(|error| self.timeout_advice(definition, error))
            .map_err(|error| start_advice(definition, error))
            .map_err(|error| super::temporary::disk_advice(error, &parent))?
        };
        self.record_output(
            self.current.lock().expect("revision lock")["ref"].as_str().unwrap_or(""),
            &output.stdout,
            &output.stderr,
        );
        let bytes = output.stdout.len() as u64;
        let (extraction, warnings) = super::limits::decode(definition, &output.stdout)?;
        let entities = extraction["entities"].as_array().map_or(0, Vec::len) as u64;
        super::sizes::record(self, definition, bytes, entities);
        Ok((extraction, warnings))
    }

    /// The `projections` Python module's directory, unpacked in this runner's
    /// cache. A cache that can't hold it never fails an extraction: the module
    /// is then missing, and an extractor that imports it says so.
    fn python_module(&self) -> Option<PathBuf> {
        crate::python::directory_in(&self.cache_base().ok()?).ok()
    }

    /// The directory of `@githubnext/projections-sdk/extractor` for Node, unpacked
    /// in this runner's cache; like [`Self::python_module`], never a failure.
    fn node_module(&self) -> Option<PathBuf> {
        crate::node::directory_in(&self.cache_base().ok()?).ok()
    }

    /// Extraction documents for several supplied extractions, each with the
    /// file it came from, made with the working tree's definition of `id`
    /// (captured once). Each fails on its own.
    pub fn supplied_documents(&self, id: &str, extractions: Vec<(Value, PathBuf)>) -> Result<Vec<Result<Value>>> {
        self.supplied_within(
            id,
            extractions.into_iter().map(|(extraction, path)| (extraction, path, None)).collect(),
        )
    }

    /// [`Runner::supplied_documents`], each extraction held to the definition's
    /// limits as an extractor's output is: its entities, and the bytes it was
    /// written in, when it came as extractor output.
    pub(super) fn supplied_within(&self, id: &str, extractions: Vec<(Value, PathBuf, Option<u64>)>) -> Result<Vec<Result<Value>>> {
        let working = self.capture("working-tree")?;
        let definition = self.definition(&working, id)?;
        let digest = self.definition_digest(&definition, &working)?;
        Ok(extractions
            .into_iter()
            .map(|(extraction, path, written)| {
                super::limits::supplied(&definition, &extraction, written)?;
                self.extraction_document(&working, &working, &definition, digest.clone(), extraction, Origin::Supplied(&path))
            })
            .collect())
    }

    /// Extracts `examined` with the definition `program` declares.
    pub(super) fn show_from(&self, examined: &Revision, program: &Revision, id: &str) -> Result<Value> {
        let definition = self.definition(program, id)?;
        self.extract(examined, &definition, program)
    }

    /// Extracts one revision. The definition comes from `definition_reference`
    /// when given, so extractions of several revisions can share one definition,
    /// and otherwise from the examined revision itself.
    pub fn show(&self, id: &str, reference: &str, definition_reference: Option<&str>) -> Result<Value> {
        let examined = self.capture(reference)?;
        match definition_reference {
            Some(other) if other != reference => {
                let program = self.capture(other)?;
                self.show_from(&examined, &program, id)
            }
            _ => self.show_from(&examined, &examined, id),
        }
    }
}

/// A relative extractor command that couldn't start says where it runs from:
/// the definition's project in the revision that supplied the definition,
/// which holds no file Git ignores, such as a virtual environment.
fn start_advice(definition: &Value, error: anyhow::Error) -> anyhow::Error {
    let command = definition["extractor"]["command"][0].as_str().unwrap_or_default();
    if !error.is::<super::StartFailure>() || !command.contains(['/', '\\']) || Path::new(command).is_absolute() {
        return error;
    }
    error.context(format!(
        "{command} runs from the definition's project in the revision that supplied the definition, \
         which holds only its committed files: a file Git ignores, such as a virtual environment's interpreter, \
         isn't there. Start the extractor with a command on PATH (python3, node) and find installed \
         dependencies through request.repository.checkout (projections help authoring)"
    ))
}

/// The longest `execution.timeoutMs` a definition may set, and so the longest any extractor runs: an hour, since a
/// toolchain's first run on a cold cache can take many minutes on a small machine.
pub(crate) const MAX_TIMEOUT_MS: u64 = 3_600_000;

/// How long a custom extractor may run when its definition doesn't say.
const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// How long a definition's extractor may run: its `execution.timeoutMs`, else
/// its built-in extractor's own default (see the extractor catalog), else
/// [`DEFAULT_TIMEOUT_MS`].
pub fn timeout_ms(definition: &Value) -> u64 {
    definition["execution"]["timeoutMs"]
        .as_u64()
        .or_else(|| definition["extractor"].as_str().and_then(extractors::default_timeout_ms))
        .unwrap_or(DEFAULT_TIMEOUT_MS)
}

/// A timeout in words: `30 s`, `3 min`, `2 min 30 s`.
pub fn timeout_text(milliseconds: u64) -> String {
    let seconds = milliseconds.div_ceil(1000);
    match (seconds / 60, seconds % 60) {
        (0, seconds) => format!("{seconds} s"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, seconds) => format!("{minutes} min {seconds} s"),
    }
}

/// The determinism class that applies to a definition: a custom extractor's
/// declared class (default `environmental`); a built-in's declared class, or a
/// less reproducible one the definition declares.
pub fn determinism(definition: &Value) -> projections_extractor_sdk::Determinism {
    use projections_extractor_sdk::Determinism;
    let declared = definition["execution"]["determinism"].as_str().and_then(Determinism::parse);
    match definition["extractor"]
        .as_str()
        .and_then(|id| extractors::determinism(id, &definition["inputs"]))
    {
        Some(builtin) => declared.map_or(builtin, |declared| declared.max(builtin)),
        None => declared.unwrap_or(Determinism::Environmental),
    }
}

/// The scope that applies to a definition, repository-relative: its own
/// `execution.scope`, else the files a built-in's inputs name, else, in a
/// nested project, the project itself. Its paths are relative to the project;
/// one that resolves to the repository's root means the whole revision (`None`).
pub fn effective_scope(definition: &Value) -> Option<Vec<String>> {
    let paths = definition_scope(definition)
        .or_else(|| {
            let builtin = definition["extractor"].as_str()?;
            let scope = extractors::scope(builtin, &definition["inputs"])?;
            artifact::scope(&json!(scope)).ok().map(|value| {
                value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|path| path.as_str().map(str::to_owned))
                    .collect()
            })
        })
        .or_else(|| (!crate::project::prefix().is_empty()).then(|| vec![".".to_owned()]))?;
    let mut resolved = Vec::new();
    for path in paths {
        let path = crate::project::resolve(&path).ok()?;
        if path.is_empty() {
            return None;
        }
        resolved.push(path);
    }
    resolved.sort();
    resolved.dedup();
    Some(resolved)
}

/// The scope a definition declares, if any (`execution.scope`), as written:
/// relative to its project.
pub fn definition_scope(definition: &Value) -> Option<Vec<String>> {
    definition["execution"]["scope"]
        .as_array()
        .map(|paths| paths.iter().filter_map(|path| path.as_str().map(str::to_owned)).collect())
}

/// Records a fresh extraction's generated values in the generation store
/// (a stale one is only assessed) and describes them in its provenance.
fn record_generations(store: &crate::generation_store::GenerationStore, placement: &Placement, mut document: Value) -> Result<Value> {
    // A stale extraction is described but not harvested.
    let harvest = if placement.fidelity == "stale" {
        store.assess(&document["extraction"])
    } else {
        store
            .harvest(&document["extraction"], crate::generation_store::Source::Local)
            .unwrap_or_else(|_| store.assess(&document["extraction"]))
    };
    if let Some(generated) = harvest.provenance() {
        document["provenance"]["generated"] = generated;
        document = artifact::validate_extraction(&document)?;
    }
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extractors_run_for_their_definitions_timeout_else_their_own_default() {
        let spring = json!({"id":"beans","extractor":"spring-di"});
        assert_eq!(timeout_ms(&spring), 180_000);
        let mut shorter = spring.clone();
        shorter["execution"] = json!({"timeoutMs": 45_000});
        assert_eq!(timeout_ms(&shorter), 45_000);
        // Each built-in declares its own: a toolchain gets minutes, an extractor that reads files keeps 30 s.
        assert_eq!(timeout_ms(&json!({"id":"api","extractor":"dotnet-public-api"})), 300_000);
        assert_eq!(timeout_ms(&json!({"id":"deps","extractor":"cargo-dependencies"})), 180_000);
        assert_eq!(timeout_ms(&json!({"id":"jobs","extractor":"github-actions-jobs"})), 30_000);
        assert_eq!(timeout_ms(&json!({"id":"custom","extractor":{"command":["node","x.js"]}})), 30_000);
        // A definition may give a cold toolchain longer than any default, up to an hour.
        let go = json!({"id":"go","extractor":"go-public-api","execution":{"timeoutMs": MAX_TIMEOUT_MS}});
        assert_eq!(timeout_ms(&go), 3_600_000);
        // Sized for a cold cache on a 2-vCPU runner, a first run's.
        assert_eq!(timeout_ms(&json!({"id":"go","extractor":"go-public-api"})), 600_000);
        assert_eq!(timeout_ms(&json!({"id":"deps","extractor":"nuget-dependencies"})), 420_000);
        assert_eq!(timeout_text(30_000), "30 s");
        assert_eq!(timeout_text(180_000), "3 min");
        assert_eq!(timeout_text(150_000), "2 min 30 s");
    }
}
