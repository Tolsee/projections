//! One projection's check: its steps, in report order.

use super::{
    Options,
    churn::churn_step,
    failed,
    renderer::{diff_step, renderer_package_step, renderer_step},
    reproducibility::{determinism_step, own_files_step, parity_step, scope_step},
    step,
};
use crate::runtime::{DefinitionSource, Runner};
use anyhow::Result;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Why a narrowed run skips a step.
const NARROWED: &str = "--scenario names only renderer scenarios, so nothing is extracted";

/// What every projection's check shares.
pub(super) struct Checker<'a> {
    pub(super) runner: &'a Runner,
    pub(super) root: PathBuf,
    pub(super) options: &'a Options,
    pub(super) has_head: bool,
    /// The browser to run renderer checks in; `None` with `--no-render`.
    pub(super) executable: Option<Result<PathBuf>>,
    /// One browser serves every projection's renderer checks and image.
    pub(super) browsers: crate::browser::Pool,
}

/// A projection whose extraction is rendered.
pub(super) struct Rendered<'a> {
    pub(super) id: &'a str,
    pub(super) definition: &'a Value,
    /// The working tree's extraction; none when only renderer scenarios are checked.
    pub(super) document: Option<&'a Value>,
    pub(super) comparison: Option<&'a Value>,
    pub(super) bundle: Option<PathBuf>,
}

impl Checker<'_> {
    /// The checked projection's report entry.
    pub(super) async fn projection(&self, definition: &Value) -> Result<Value> {
        let id = definition["id"].as_str().unwrap_or_default().to_owned();
        let options = self.options;
        let mut steps = vec![step("definition", "Definition", "pass", "Valid")];
        // Only renderer scenarios are checked: nothing is extracted, compared or tested.
        let narrowed = options.renderer_only();
        let extraction = if narrowed {
            steps.push(step("extract", self.source(), "skip", NARROWED));
            None
        } else {
            self.extract(&id, &mut steps)?
        };
        if let (Some(document), None) = (&extraction, &options.from) {
            steps.push(determinism_step(self.runner, &id, definition, document, options.strict_determinism));
            if let Some(step) = scope_step(self.runner, &id) {
                steps.push(step);
            }
            if let Some(step) = own_files_step(self.runner, &id, document) {
                steps.push(step);
            }
        }
        if let Some(step) = extraction.as_ref().and_then(|document| churn_step(definition, document)) {
            steps.push(step);
        }
        let comparison = if extraction.is_some() {
            self.compare(&id, &mut steps)
        } else {
            None
        };
        if let Some(reference) = &options.parity {
            steps.push(parity_step(self.runner, &id, reference));
        }
        // Tests use their own fixtures, so they run even when extraction failed.
        steps.push(if narrowed {
            step(crate::comparator_tests::STEP, "Comparator tests", "skip", NARROWED)
        } else {
            crate::comparator_tests::check_step(&self.root, self.runner, definition, options.update, options.coverage)
        });
        steps.extend(super::rules::steps(
            self.runner,
            &id,
            extraction.as_ref(),
            narrowed.then_some(NARROWED),
        ));
        let (renderer, bundle) = renderer_step(&self.root, definition);
        let renderer_failed = renderer["status"] == "fail";
        steps.push(renderer);
        steps.extend(renderer_package_step(&self.root, definition));
        if !renderer_failed && let Some(modes) = diff_step(definition, bundle.as_deref()) {
            steps.push(modes);
        }
        let skipped = |message: String| step("render", "Renderer checks", "skip", message);
        match (&extraction, &self.executable) {
            (_, None) => steps.push(skipped("--no-render".into())),
            (None, _) if !narrowed => steps.push(skipped("Nothing extracted to render".into())),
            (_, _) if renderer_failed => {
                steps.push(skipped("The renderer bundle isn't available".into()));
            }
            (_, _) if bundle.is_some() && !self.runner.trust => steps.push(step(
                "render",
                "Renderer checks",
                "fail",
                "The custom renderer is repository code, so it runs only with --trust: pass --trust (in VS Code, trust the workspace), or --no-render to skip its checks",
            )),
            (_, Some(Err(error))) => steps.push(skipped(format!("{error:#}. Pass --browser, or --no-render to skip them"))),
            (document, Some(Ok(executable))) => {
                let target = Rendered {
                    id: &id,
                    definition,
                    document: document.as_ref(),
                    comparison: comparison.as_ref(),
                    bundle,
                };
                self.render(target, executable, &mut steps).await?;
            }
        }
        let ok = steps.iter().all(|step| step["status"] != "fail");
        Ok(json!({
            "id": id, "title": definition["title"].as_str().unwrap_or(&id), "ok": ok, "steps": steps,
        }))
    }

    /// The extraction step: the working tree's extraction, or the supplied one. A supplied file the check can't use
    /// fails the command, as an input error, rather than the step.
    fn extract(&self, id: &str, steps: &mut Vec<Value>) -> Result<Option<Value>> {
        let source = self.source();
        let extracted = match &self.options.from {
            Some(file) => self.runner.extraction_input(file, Some(id), crate::runtime::Accepted::EXTRACTION),
            None => self.runner.show(id, "working-tree", None),
        };
        Ok(match extracted {
            Err(error) if error.is::<crate::runtime::InvalidInput>() => return Err(error),
            // At the checked revision a declared input that doesn't exist is a misconfiguration,
            // even though another revision of a comparison may lack it.
            Ok(document) if !crate::artifact::missing_inputs(&document).is_empty() => {
                steps.push(missing_inputs(source, id, &document));
                None
            }
            Ok(document) => {
                steps.push(step("extract", source, "pass", summary(&document)));
                Some(document)
            }
            Err(error) => {
                steps.push(failed("extract", source, &error));
                None
            }
        })
    }

    fn source(&self) -> &'static str {
        if self.options.from.is_some() {
            "Supplied extraction"
        } else {
            "Working tree extraction"
        }
    }

    /// The comparison with HEAD under the working tree's definition, when one runs.
    fn compare(&self, id: &str, steps: &mut Vec<Value>) -> Option<Value> {
        const TITLE: &str = "Comparison with HEAD";
        if self.options.from.is_some() {
            steps.push(step("compare", TITLE, "skip", "--from checks a supplied extraction alone"));
            return None;
        }
        if !self.has_head {
            steps.push(step("compare", TITLE, "skip", "No commits yet"));
            return None;
        }
        match self.runner.compare_with(id, "HEAD", "working-tree", DefinitionSource::Head) {
            Ok(compared) => {
                let document = compared.document;
                steps.push(compared_step(&document));
                Some(document)
            }
            Err(error) => {
                let mut value = failed("compare", TITLE, &error);
                // HEAD may predate what the extractor reads; the working tree is what matters.
                value["status"] = json!("warn");
                value["message"] = json!(format!(
                    "HEAD couldn't be extracted with the working tree's definition: {}",
                    value["message"].as_str().unwrap_or_default()
                ));
                steps.push(value);
                None
            }
        }
    }
}

fn compared_step(document: &Value) -> Value {
    let changes = document["comparison"]["changes"].as_array().map_or(0, Vec::len);
    let count = document["comparison"]["steps"].as_array().map_or(0, Vec::len);
    let hint = if changes == 0 {
        ". Nothing changed, so it exercises no comparison checks; compare real history with compare v1..v2 -p ID --definition-revision working-tree, and a renderer package's scenarios.json comparisons run here"
    } else {
        ""
    };
    step(
        "compare",
        "Comparison with HEAD",
        "pass",
        format!("{changes} changes in {count} steps since HEAD (the working tree's definition applied to both){hint}"),
    )
}

/// The failed extraction step of a revision that lacks declared inputs. When what the projection describes is absent
/// there (its `presence`, or the legacy inference for an extraction that omits it), the projection describes nothing,
/// and the step says so rather than that an input is missing.
fn missing_inputs(source: &str, id: &str, document: &Value) -> Value {
    let message = if crate::artifact::subject_absent(document) {
        format!(
            "{} at {}, so projection {} describes nothing there. Fix the projection's inputs, or remove the projection.",
            crate::artifact::missing_input_clauses(document),
            crate::artifact::revision_name(document),
            crate::runtime::code(id),
        )
    } else {
        format!(
            "{} Fix the projection's inputs.",
            crate::artifact::missing_input_sentences(document)
        )
    };
    step("extract", source, "fail", message)
}

fn summary(document: &Value) -> String {
    let extraction = &document["extraction"];
    let count = |key: &str| extraction[key].as_array().map_or(0, Vec::len);
    format!(
        "{} entities, {} relationships ({})",
        count("entities"),
        count("relationships"),
        extraction["schema"].as_str().unwrap_or("unknown schema")
    )
}

impl Rendered<'_> {
    /// The renderer's name, from a custom bundle's manifest or the definition.
    pub(super) fn renderer_name(&self) -> Result<Value> {
        Ok(match &self.bundle {
            Some(bundle) => {
                crate::fixtures::renderer_manifest(&serde_json::from_slice(&std::fs::read(bundle.join("renderer.json"))?)?)?["name"].clone()
            }
            None => self.definition["renderer"].clone(),
        })
    }

    /// The scenarios file the check writes, and a custom renderer's own.
    pub(super) fn sources(&self, root: &Path, written: Option<PathBuf>) -> Vec<PathBuf> {
        // A custom renderer's own scenarios are checked too: they
        // exercise comparisons the working tree may not have.
        let mut sources: Vec<PathBuf> = written.into_iter().collect();
        if let Some(file) = crate::dev_server::package(root, self.definition)
            .map(|package| package.join("scenarios.json"))
            .filter(|file| file.is_file())
        {
            sources.push(file);
        }
        sources
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    fn document(presence: Option<&str>, entities: serde_json::Value) -> serde_json::Value {
        lacking(presence, entities, json!([".github/workflows/ci.yml"]))
    }

    fn lacking(presence: Option<&str>, entities: serde_json::Value, missing: serde_json::Value) -> serde_json::Value {
        let mut extraction = json!({"protocolVersion": 0, "schema": "dag/v0", "entities": entities, "relationships": [],
            "missingInputs": missing});
        if let Some(presence) = presence {
            extraction["presence"] = json!(presence);
        }
        json!({"extraction": extraction, "provenance": {"revision": {"kind": "working-tree"}}})
    }

    #[test]
    fn an_absent_subject_says_the_projection_describes_nothing() {
        let step = super::missing_inputs("Working tree extraction", "ci", &document(Some("absent"), json!([])));
        assert_eq!(step["status"], "fail");
        assert_eq!(
            step["message"],
            "`.github/workflows/ci.yml` doesn't exist at the working tree, so projection `ci` describes nothing there. Fix the projection's inputs, or remove the projection."
        );
        // A pattern among them matches no files, rather than not existing.
        let step = super::missing_inputs(
            "Working tree extraction",
            "api",
            &lacking(Some("absent"), json!([]), json!(["src/*.ts", "tsconfig.json"])),
        );
        assert_eq!(
            step["message"],
            "`tsconfig.json` doesn't exist and `src/*.ts` matches no files at the working tree, so projection `api` describes nothing there. Fix the projection's inputs, or remove the projection."
        );
    }

    #[test]
    fn a_missing_input_of_a_present_subject_keeps_the_input_wording() {
        // Reported present wins over the legacy inference, which would read an empty extraction with missing inputs as absent.
        let step = super::missing_inputs("Working tree extraction", "ci", &document(Some("present"), json!([])));
        assert_eq!(
            step["message"],
            "Declared input `.github/workflows/ci.yml` doesn't exist at the working tree. Fix the projection's inputs."
        );
        // Omitted presence falls back to the inference: an empty extraction naming missing inputs is absent.
        let step = super::missing_inputs("Working tree extraction", "ci", &document(None, json!([])));
        assert!(step["message"].as_str().unwrap().contains("describes nothing there"));
    }
}
