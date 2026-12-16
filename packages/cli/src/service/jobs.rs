//! Extraction, comparison and enforcement jobs: queued, run one at a time, and cancelled.

use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
};

use anyhow::Result;
use axum::{extract::Request, http::StatusCode, response::Response};
use serde_json::{Value, json};
use tokio::sync::Notify;
use uuid::Uuid;

use super::{
    http::{HttpError, diagnostic, error_diagnostics, json_response, request_body, utf16_len},
    state::{ServiceState, WORKING_TREE},
};
use crate::runtime::{DefinitionSource, RulesSource, Runner, Verify, verify};

/// The most jobs running or waiting at once.
pub(super) const MAX_QUEUED_JOBS: usize = 16;
pub(super) struct Job {
    pub(super) id: String,
    pub(super) runner: Runner,
    pub(super) state: Mutex<JobState>,
    pub(super) finished: Notify,
}

/// What a job collected: its document (`extraction`, `comparison` or an
/// enforcement's `enforcement`), an extraction's verification (or why its
/// rules couldn't be enforced) and its notices.
pub(super) struct Collected {
    pub(super) kind: &'static str,
    pub(super) document: Value,
    pub(super) verification: Verification,
    pub(super) notices: Vec<String>,
}

/// An extraction's structural verification.
#[derive(Default)]
pub(super) enum Verification {
    /// A comparison, an extraction whose projection has no rules file, or a cancelled job.
    #[default]
    None,
    Enforced(Value),
    /// The rules couldn't be enforced: the diagnostics say why.
    Failed(Vec<Value>),
}

/// Where a job is. Waiting for its turn and running are both `running` on the wire: clients poll while it is.
pub(super) enum JobState {
    Queued,
    Running,
    Completed(Collected),
    Failed {
        diagnostics: Vec<Value>,
    },
    /// Cancelled before it ran, or while it ran, with what it collected regardless.
    Cancelled(Option<Collected>),
}

impl JobState {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Queued | Self::Running => "running",
            Self::Completed(_) => "completed",
            Self::Failed { .. } => "failed",
            Self::Cancelled(_) => "cancelled",
        }
    }

    pub(super) fn finished(&self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }
}

impl Job {
    pub(super) fn value(&self) -> Value {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (diagnostics, collected): (&[Value], Option<&Collected>) = match &*state {
            JobState::Queued | JobState::Running | JobState::Cancelled(None) => (&[], None),
            JobState::Completed(collected) | JobState::Cancelled(Some(collected)) => (&[], Some(collected)),
            JobState::Failed { diagnostics } => (diagnostics, None),
        };
        let notices: &[String] = collected.map_or(&[], |collected| &collected.notices);
        let mut value = json!({
            "id": self.id,
            "status": state.name(),
            "outputs": *self.runner.outputs.lock().unwrap_or_else(|e| e.into_inner()),
            "diagnostics": diagnostics,
            "notices": notices,
        });
        if let Some(collected) = collected {
            value[collected.kind] = collected.document.clone();
            match &collected.verification {
                Verification::None => {}
                Verification::Enforced(verification) => value["verification"] = verification.clone(),
                Verification::Failed(diagnostics) => value["verificationDiagnostics"] = json!(diagnostics),
            }
        }
        value
    }

    pub(super) fn running(&self) -> bool {
        !self.state.lock().unwrap_or_else(|e| e.into_inner()).finished()
    }

    fn set(&self, state: JobState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = state;
    }

    pub(super) async fn wait(&self) {
        loop {
            let notified = self.finished.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !self.running() {
                return;
            }
            notified.await;
        }
    }
}

pub(super) struct RunRequest {
    pub(super) id: String,
    pub(super) before: String,
    pub(super) after: Option<String>,
    pub(super) definition: DefinitionSource,
    pub(super) definition_revision: Option<String>,
    /// The projection whose rules judge an extraction: another projection's
    /// when its extractor made the extraction for this one.
    pub(super) rules_id: Option<String>,
}

pub(super) fn run_request(value: Value) -> Result<RunRequest, HttpError> {
    let invalid = || {
        HttpError::new(
            StatusCode::BAD_REQUEST,
            "Run request requires projectionId, before, and optional after, definition (base|head, comparisons) or definitionRevision (the revision whose definition applies to every side), and rulesProjectionId (the projection whose structural rules judge an extraction); trust cannot be supplied by HTTP",
        )
    };
    let fields = value.as_object().ok_or_else(invalid)?;
    if fields.keys().any(|key| {
        ![
            "projectionId",
            "before",
            "after",
            "definition",
            "definitionRevision",
            "rulesProjectionId",
        ]
        .contains(&key.as_str())
    }) {
        return Err(invalid());
    }
    let projection = |value: Option<&Value>| -> Result<String, HttpError> {
        let id = value.and_then(Value::as_str).ok_or_else(invalid)?;
        if id.is_empty()
            || id.len() > 100
            || !id.as_bytes()[0].is_ascii_alphanumeric()
            || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        {
            return Err(invalid());
        }
        Ok(id.to_owned())
    };
    let id = projection(fields.get("projectionId"))?;
    let rules_id = match fields.get("rulesProjectionId") {
        Some(_) if fields.contains_key("after") => return Err(invalid()),
        value => value.map(|value| projection(Some(value))).transpose()?,
    };
    let revision = |value: Option<&Value>| -> Result<String, HttpError> {
        let text = value.and_then(Value::as_str).ok_or_else(invalid)?;
        if text.is_empty() || utf16_len(text) > 1024 {
            return Err(invalid());
        }
        Ok(text.to_owned())
    };
    let after = fields.get("after").map(|value| revision(Some(value))).transpose()?;
    let definition = match fields.get("definition") {
        None => DefinitionSource::Base,
        Some(value) if after.is_some() && value == "base" => DefinitionSource::Base,
        Some(value) if after.is_some() && value == "head" => DefinitionSource::Head,
        Some(_) => return Err(invalid()),
    };
    let definition_revision = match fields.get("definitionRevision") {
        Some(_) if fields.contains_key("definition") => return Err(invalid()),
        value => value.map(|value| revision(Some(value))).transpose()?,
    };
    Ok(RunRequest {
        id,
        before: revision(fields.get("before"))?,
        after,
        definition,
        definition_revision,
        rules_id,
    })
}

pub(super) async fn start(state: &Arc<ServiceState>, request: Request) -> Result<Response, HttpError> {
    if state.document.is_some() {
        return Err(HttpError::new(StatusCode::FORBIDDEN, "Offline review never executes extractors"));
    }
    let input = run_request(request_body(request).await?)?;
    let root = state.repo.clone();
    let kind = if input.after.is_some() { "comparison" } else { "extraction" };
    spawn(state, move |runner| {
        let (document, notices, rules) = collect(runner, &root, &input)?;
        let verification = match rules {
            Some(rules) if !runner.cancel.load(Ordering::SeqCst) => verified(&input, rules, &document),
            _ => Verification::None,
        };
        Ok(Collected {
            kind,
            document,
            verification,
            notices,
        })
    })
}

/// `POST /api/enforce`: a job that extracts the working tree as trust allows (a repository extractor runs only with
/// `--trust`) and enforces the selected projections' rules on it, its result the job's `enforcement`. As a job, it
/// takes as long as the extractions do and can be cancelled.
pub(super) async fn enforce(state: &Arc<ServiceState>, request: Request) -> Result<Response, HttpError> {
    if state.document.is_some() {
        return Err(HttpError::new(
            StatusCode::FORBIDDEN,
            "Offline review has no repository, so nothing to enforce rules on",
        ));
    }
    let body = request_body(request).await?;
    let input =
        crate::rules_api::EnforceRequest::parse(&body).map_err(|error| HttpError::new(StatusCode::BAD_REQUEST, format!("{error:#}")))?;
    spawn(state, move |runner| {
        Ok(Collected {
            kind: "enforcement",
            document: crate::rules_api::enforce(runner, &input)?,
            verification: Verification::None,
            notices: Vec::new(),
        })
    })
}

/// Queues a job that runs `work` in its turn, answering `202` with the job.
fn spawn(state: &Arc<ServiceState>, work: impl FnOnce(&Runner) -> Result<Collected> + Send + 'static) -> Result<Response, HttpError> {
    let job = {
        let mut jobs = state.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if state.closing.load(Ordering::SeqCst) {
            return Err(HttpError::new(StatusCode::SERVICE_UNAVAILABLE, "Inspector is closing"));
        }
        // Jobs queue and run one at a time; a client that piles up more
        // than this many is refused.
        if jobs.iter().filter(|job| job.running()).count() >= MAX_QUEUED_JOBS {
            return Err(HttpError::new(
                StatusCode::CONFLICT,
                "Too many Inspector collections are waiting; cancel some first",
            ));
        }
        // Four finished results are kept; running and queued jobs always are.
        while jobs.iter().filter(|job| !job.running()).count() >= 4 {
            let Some(index) = jobs.iter().position(|job| !job.running()) else {
                break;
            };
            jobs.remove(index);
        }
        let job = Arc::new(Job {
            id: Uuid::new_v4().to_string(),
            runner: state.runner(),
            state: Mutex::new(JobState::Queued),
            finished: Notify::new(),
        });
        jobs.push_back(job.clone());
        job
    };
    let created = job.value();
    let queue = state.clone();
    tokio::spawn(async move {
        let _turn = queue.collecting.lock().await;
        // Cancelled (or the service closed) while it waited: it never runs.
        if job.runner.cancel.load(Ordering::SeqCst) {
            job.set(JobState::Cancelled(None));
            job.finished.notify_waiters();
            return;
        }
        job.set(JobState::Running);
        let runner = job.runner.clone();
        let collected = tokio::task::spawn_blocking(move || work(&runner)).await;
        let cancelled = job.runner.cancel.load(Ordering::SeqCst);
        job.set(match collected {
            Ok(Ok(collected)) if cancelled => JobState::Cancelled(Some(collected)),
            Ok(Ok(collected)) => JobState::Completed(collected),
            _ if cancelled => JobState::Cancelled(None),
            Ok(Err(error)) => JobState::Failed {
                diagnostics: error_diagnostics(&error),
            },
            Err(error) => JobState::Failed {
                diagnostics: vec![diagnostic(error.to_string())],
            },
        });
        job.finished.notify_waiters();
    });
    Ok(json_response(StatusCode::ACCEPTED, created))
}

/// The rules an extraction job read, from the revision whose definition extracted it.
type Rules = Result<Option<RulesSource>>;

/// Runs a job's extraction or comparison: its document and notices, and for
/// an extraction, its projection's rules.
fn collect(runner: &Runner, root: &Path, input: &RunRequest) -> Result<(Value, Vec<String>, Option<Rules>)> {
    let run = || match (&input.after, &input.definition_revision) {
        (Some(after), Some(definition)) => runner
            .compare_using(&input.id, &input.before, after, definition)
            .map(|compared| (compared.document, compared.notices, None)),
        (Some(after), None) => runner
            .compare_with(&input.id, &input.before, after, input.definition)
            .map(|compared| (compared.document, compared.notices, None)),
        (None, definition) => runner
            .show_with_rules(
                &input.id,
                &input.before,
                definition.as_deref(),
                input.rules_id.as_deref().unwrap_or(&input.id),
            )
            .map(|(document, rules)| (document, Vec::new(), Some(rules))),
    };
    let live = [
        Some(input.before.as_str()),
        input.after.as_deref(),
        input.definition_revision.as_deref(),
    ]
    .contains(&Some(WORKING_TREE));
    if !live {
        return run();
    }
    // A working-tree run reads the projection's program once it has
    // settled. Failing while it was being written (a half-written
    // definition that doesn't parse), it is transient: read again once
    // the files are quiet.
    let read = crate::workspace::settled_inputs(root, &input.id);
    match run() {
        Err(error) if !runner.cancel.load(Ordering::SeqCst) => {
            if crate::workspace::settled_inputs(root, &input.id) == read {
                return Err(error);
            }
            run().map(|(document, mut notices, rules)| {
                notices.push(format!(
                    "The projection's files changed while they were read ({error:#}); extracted again once they settled."
                ));
                (document, notices, rules)
            })
        }
        result => result,
    }
}

/// An extraction's verification: the rules read from the revision whose
/// definition extracted it judge it. Failing to enforce them never fails the
/// job: its diagnostics say why, and the extraction is shown alone.
fn verified(input: &RunRequest, rules: Rules, document: &Value) -> Verification {
    let id = input.rules_id.as_deref().unwrap_or(&input.id);
    match rules.and_then(|source| source.map(|source| verify(id, &source, document, Verify::default())).transpose()) {
        Ok(Some(verification)) => Verification::Enforced(verification),
        Ok(None) => Verification::None,
        Err(error) => Verification::Failed(vec![crate::runtime::diagnostic(&error)]),
    }
}
