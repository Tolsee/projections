//! What a workflow may write, through gh-aw's safe outputs: each handler with
//! its limits and target repositories, custom safe-output jobs, and whether
//! outputs are only staged (previewed).

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// `safe-outputs` keys that configure every handler rather than enable one.
const GLOBAL: &[&str] = &[
    "actions",
    "activation-comments",
    "allowed-domains",
    "allowed-github-references",
    "body-footer",
    "claim-adapters",
    "concurrency-group",
    "data",
    "env",
    "environment",
    "failure-issue-repo",
    "footer",
    "github-app",
    "github-token",
    "group-reports",
    "id-token",
    "jobs",
    "max-bot-mentions",
    "max-patch-files",
    "max-patch-size",
    "mentions",
    "messages",
    "needs",
    "report-failed-jobs",
    "report-failure-as-issue",
    "require-agent-success",
    "runs-on",
    "scripts",
    "staged",
    "steer",
    "steps",
    "threat-detection",
    "timeout-minutes",
    "urls",
];

/// A handler's settings that widen or narrow what it may do, as the extraction names them: its limits, where it may
/// write, what it may and may never touch, what an item must have before it acts, and what it does on its own. Presentation
/// (`footer`, `samples`, `messages`) and credentials (`github-token`, `github-app`, which `secrets` covers) are left out.
const LIMITS: &[(&str, &str)] = &[
    ("max", "max"),
    ("max-labels", "maxLabels"),
    ("max-patch-size", "maxPatchSize"),
    ("max-patch-files", "maxPatchFiles"),
    ("max-size", "maxSize"),
    ("max-uploads", "maxUploads"),
    ("max-links", "maxLinks"),
    ("target", "target"),
    ("target-repo", "targetRepo"),
    ("target-ref", "targetRef"),
    ("head-repo", "headRepo"),
    ("base-branch", "baseBranch"),
    ("allowed-repos", "allowedRepos"),
    ("allowed-pull-request-repos", "allowedPullRequestRepos"),
    ("staged", "staged"),
    ("draft", "draft"),
    ("auto-merge", "autoMerge"),
    ("allowed", "allowed"),
    ("blocked", "blocked"),
    ("allowed-labels", "allowedLabels"),
    ("allowed-add", "allowedAdd"),
    ("allowed-remove", "allowedRemove"),
    ("allowed-transitions", "allowedTransitions"),
    ("allowed-files", "allowedFiles"),
    ("excluded-files", "excludedFiles"),
    ("protected-files", "protectedFiles"),
    ("allow-workflows", "allowWorkflows"),
    ("allowed-branches", "allowedBranches"),
    ("allowed-base-branches", "allowedBaseBranches"),
    ("allowed-refs", "allowedRefs"),
    ("allowed-events", "allowedEvents"),
    ("allowed-reviewers", "allowedReviewers"),
    ("allowed-team-reviewers", "allowedTeamReviewers"),
    ("allowed-fields", "allowedFields"),
    ("allowed-reasons", "allowedReasons"),
    ("allowed-workflows", "allowedWorkflows"),
    ("allowed-pull-requests", "allowedPullRequests"),
    ("allowed-exts", "allowedExts"),
    ("allowed-paths", "allowedPaths"),
    ("required-labels", "requiredLabels"),
    ("required-title-prefix", "requiredTitlePrefix"),
    ("required-checks", "requiredChecks"),
    ("required-approvers", "requiredApprovers"),
    ("create-if-missing", "createIfMissing"),
    ("workflows", "workflows"),
];

/// One safe output handler a workflow enables: what it may write, with the settings that widen or narrow it.
#[derive(Debug, Clone, PartialEq)]
pub struct Handler {
    /// The handler's type, its key under `safe-outputs` (`create-issue`, `add-comment`, `dispatch-workflow`).
    pub kind: String,
    /// Each of its limits it sets (`max`, `target-repo`, `allowed-labels`, …), under its extraction name (`max`,
    /// `targetRepo`, `allowedLabels`), with gh-aw's default `max` when it sets none.
    pub limits: Map<String, Value>,
    /// Whether its `max` is gh-aw's default, as it sets none.
    pub max_defaulted: bool,
}

impl Handler {
    /// The handler as extraction data: `{kind, max?, maxDeclared?, …}`, `maxDeclared` being `false` for gh-aw's default
    /// `max`.
    pub fn data(&self) -> Value {
        let mut handler = self.limits.clone();
        handler.insert("kind".into(), json!(self.kind));
        if self.max_defaulted {
            handler.insert("maxDeclared".into(), json!(false));
        }
        Value::Object(handler)
    }

    /// The workflows it starts, by name as written: a `dispatch-workflow` or `call-workflow` handler's `workflows`.
    pub fn workflows(&self) -> Vec<String> {
        match self.limits.get("workflows") {
            Some(Value::String(name)) => vec![name.clone()],
            Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            _ => vec![],
        }
    }
}

/// One handler of `kind` set to `value`, each of [`LIMITS`] it sets under its extraction name, with gh-aw's default
/// `max` when it sets none.
fn handler(kind: &str, value: &Value) -> Handler {
    let mut limits = Map::new();
    if let Some(settings) = value.as_object() {
        for (key, name) in LIMITS {
            if let Some(setting) = settings.get(*key).filter(|setting| !setting.is_null()) {
                limits.insert((*name).into(), setting.clone());
            }
        }
    }
    let mut max_defaulted = false;
    if !limits.contains_key("max")
        && let Some(default) = crate::fields::default_max(kind)
    {
        limits.insert("max".into(), default.clone());
        max_defaulted = true;
    }
    Handler {
        kind: kind.to_owned(),
        limits,
        max_defaulted,
    }
}

/// What a workflow may write through gh-aw's safe outputs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SafeOutputs {
    /// Each handler it enables, sorted by kind; one set to `false` is off, and imports add handlers the workflow
    /// doesn't define (gh-aw allows each type once).
    pub handlers: Vec<Handler>,
    /// The custom safe-output jobs, by name, of the workflow and what it imports, sorted.
    pub jobs: Vec<String>,
    /// Whether outputs are only staged (previewed), not written.
    pub staged: bool,
    /// `safe-outputs.allowed-domains`, as written (`null` when unset).
    pub allowed_domains: Value,
    /// The import that added each handler the workflow itself doesn't define, by kind.
    pub sources: BTreeMap<String, String>,
}

impl SafeOutputs {
    /// The safe outputs as extraction data: `{handlers, jobs, staged, allowedDomains, sources}`.
    pub fn data(&self) -> Value {
        let sources: Map<String, Value> = self.sources.iter().map(|(kind, via)| (kind.clone(), json!([via]))).collect();
        json!({
            "handlers": self.handlers.iter().map(Handler::data).collect::<Vec<_>>(),
            "jobs": self.jobs,
            "staged": self.staged,
            "allowedDomains": self.allowed_domains,
            "sources": sources,
        })
    }
}

/// The workflow's safe outputs, from its front matter and those of the files it imports (`(path, front matter)`).
pub fn outputs(front: &Map<String, Value>, imports: &[(String, Map<String, Value>)]) -> SafeOutputs {
    let mut handlers: BTreeMap<String, Handler> = BTreeMap::new();
    let mut jobs: Vec<String> = Vec::new();
    let mut sources = BTreeMap::new();
    let declared = std::iter::once((None, front)).chain(imports.iter().map(|(path, front)| (Some(path.as_str()), front)));
    for (via, front) in declared {
        let Some(outputs) = front.get("safe-outputs").and_then(Value::as_object) else {
            continue;
        };
        for (kind, value) in outputs {
            if GLOBAL.contains(&kind.as_str()) || *value == Value::Bool(false) || handlers.contains_key(kind) {
                continue;
            }
            handlers.insert(kind.clone(), handler(kind, value));
            if let Some(via) = via {
                sources.insert(kind.clone(), via.to_owned());
            }
        }
        if let Some(custom) = outputs.get("jobs").and_then(Value::as_object) {
            jobs.extend(custom.keys().cloned());
        }
    }
    jobs.sort();
    jobs.dedup();
    let settings = front.get("safe-outputs").and_then(Value::as_object);
    let setting = |key: &str| settings.and_then(|settings| settings.get(key)).cloned().unwrap_or(Value::Null);
    SafeOutputs {
        handlers: handlers.into_values().collect(),
        jobs,
        staged: setting("staged") == Value::Bool(true),
        allowed_domains: setting("allowed-domains"),
        sources,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_handlers_with_their_limits() {
        let front = json!({"safe-outputs": {
            "add-comment": null,
            "create-issue": {"max": 3, "target-repo": "org/tracker", "labels": ["x"]},
            "noop": false,
            "staged": true,
            "jobs": {"notify": {}}
        }});
        let imported = json!({"safe-outputs": {"add-labels": {"allowed": ["bug"], "blocked": ["pilot:*"], "max-labels": 3, "footer": false}, "add-comment": {"max": 9}}});
        let outputs = outputs(
            front.as_object().unwrap(),
            &[("shared/a.md".into(), imported.as_object().unwrap().clone())],
        )
        .data();
        assert_eq!(
            outputs["handlers"],
            json!([
                {"kind": "add-comment", "max": 1, "maxDeclared": false},
                {"kind": "add-labels", "allowed": ["bug"], "blocked": ["pilot:*"], "maxLabels": 3, "max": 5, "maxDeclared": false},
                {"kind": "create-issue", "max": 3, "targetRepo": "org/tracker"}
            ])
        );
        assert_eq!(outputs["jobs"], json!(["notify"]));
        assert_eq!(outputs["staged"], true);
        assert_eq!(outputs["sources"], json!({"add-labels": ["shared/a.md"]}));
    }
}
