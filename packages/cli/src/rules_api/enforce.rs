//! Enforcing projections' structural rules on the working tree for an editor:
//! each projection's verification, as `projections enforce` makes it, with
//! what it finds as problems at their places (the SARIF log's results).

use super::located::unenforceable;
use crate::runtime::{self, Runner};
use crate::verification::sarif;
use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

/// What `POST /api/enforce` enforces.
pub struct EnforceRequest {
    /// The projection; every one with a rules file when absent.
    pub projection: Option<String>,
    /// An inconclusive rule fails, rather than warns.
    pub strict: bool,
}

impl EnforceRequest {
    pub fn parse(body: &Value) -> Result<Self> {
        let fields = body.as_object().context("The body must be an object")?;
        if let Some(key) = fields.keys().find(|key| !["projection", "strict"].contains(&key.as_str())) {
            bail!("Unknown field {key}: expected projection or strict");
        }
        let projection = match fields.get("projection") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
            Some(_) => bail!("projection must be a projection's ID"),
        };
        let strict = match fields.get("strict") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(strict)) => *strict,
            Some(_) => bail!("strict must be a boolean"),
        };
        Ok(Self { projection, strict })
    }
}

/// One projection's enforcement: its verification with its problems, or why its rules couldn't be enforced.
pub fn projection(runner: &Runner, id: &str, source: &Result<runtime::RulesSource>, strict: bool) -> Value {
    let verified = (|| -> Result<(Value, &runtime::RulesSource)> {
        let source = source.as_ref().map_err(|error| anyhow::anyhow!("{error:#}"))?;
        let document = runner.show(id, "working-tree", None)?;
        let mut verification = runtime::verify(id, source, &document, runtime::Verify { strict, recording: false })?;
        runner.locate(&document, &mut verification)?;
        Ok((verification, source))
    })();
    match verified {
        Ok((verification, source)) => json!({
            "projection": id,
            "rules": source.path,
            "enforcement": verification["enforcement"],
            "problems": sarif::problems(&verification, &source.text),
            "verification": verification,
        }),
        Err(error) => {
            let (path, texts) = match source {
                Ok(source) => {
                    let mut texts = vec![(source.path.as_str(), source.text.as_str())];
                    texts.extend(source.tests.as_ref().map(|(path, text)| (path.as_str(), text.as_str())));
                    (source.path.clone(), texts)
                }
                Err(unreadable) => (
                    runtime::UnreadableRules::path(unreadable).unwrap_or_default().to_owned(),
                    Vec::new(),
                ),
            };
            // Only the rules' own failures are problems in the rules file; an extraction that failed says why.
            let rules_failure = runtime::InvalidRules::of(&error).is_some() || source.is_err();
            json!({
                "projection": id,
                "rules": path,
                "enforcement": "fail",
                "error": runtime::diagnostic(&error),
                "problems": if rules_failure { unenforceable(&error, &path, &texts) } else { Vec::new() },
            })
        }
    }
}

/// `POST /api/enforce`'s job: extracts the working tree for each selected projection with a rules file and enforces
/// its rules: `{enforcement, projections: [{projection, rules, enforcement, problems, verification | error}]}`, each
/// problem `{rule, level, message, location: {path, line?, column?}}`, the job's `enforcement`.
pub fn enforce(runner: &Runner, request: &EnforceRequest) -> Result<Value> {
    let ids = request.projection.clone().into_iter().collect();
    let selected = runner.rules_selected("working-tree", ids)?;
    let mut projections: Vec<Value> = Vec::new();
    for (id, source) in &selected {
        // A cancelled job extracts no further projections.
        runner.check_cancelled()?;
        projections.push(projection(runner, id, source, request.strict));
    }
    runner.check_cancelled()?;
    let levels: Vec<&str> = projections
        .iter()
        .map(|projection| projection["enforcement"].as_str().unwrap_or("fail"))
        .collect();
    let enforcement = crate::verification::overall(&levels);
    Ok(json!({"enforcement": enforcement, "projections": projections}))
}
