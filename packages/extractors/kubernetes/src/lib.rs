//! The core of the `kubernetes-resources` built-in, public so a team composes its own cluster conventions on top of it
//! rather than fork it: the Kubernetes objects a repository's manifests declare, as `architecture/v0` resources in the
//! infrastructure vocabulary, and the references between them.
//!
//! Each object is a resource in its namespace, with its fields as values. No cluster is read, and nothing runs but the
//! user's own `helm`, with trust, when the definition names a chart to render.
//!
//! The built-in is [`defaults`], a composition of named stages over a [`Cluster`], whose objects are read first:
//! [`STAGE_NAMESPACES`], [`STAGE_NETWORKING`], [`STAGE_WORKLOADS`], [`STAGE_SCALING`] and [`STAGE_ACCESS`]. A team's
//! conventions are stages of its own: each [`Resource`] keeps the [`Object`] it was read from, so a stage reads what the
//! convention keeps there (an owner annotation, a custom resource's fields), and adds to the resource's data, adds a
//! reference ([`Cluster::refer`]) or removes the resource ([`Cluster::remove`]). [`main`] runs a composition as an
//! extractor.
//!
//! ```no_run
//! use projections_extractor_kubernetes::{STAGE_ACCESS, Stage, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     let owners = Stage::new("owners", |cluster| {
//!         for resource in &mut cluster.resources {
//!             let owner = resource.object.as_ref().and_then(|object| object.annotation("example.com/owner"));
//!             if let Some(owner) = owner.map(str::to_owned) {
//!                 resource.entity["data"]["owner"] = owner.into();
//!             }
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_kubernetes::main(|| defaults().after(STAGE_ACCESS, [owners]))
//! }
//! ```

mod cluster;
mod documents;
mod object;
mod pipeline;
mod references;
mod values;

pub use cluster::{Cluster, Reference, Resource};
pub use documents::{Manifest, declares_object, in_chart_templates};
pub use object::{Object, object_id};
pub use pipeline::{Pipeline, STAGE_ACCESS, STAGE_NAMESPACES, STAGE_NETWORKING, STAGE_SCALING, STAGE_WORKLOADS, Stage, defaults};
pub use values::{SENSITIVE, UNSTABLE, values};

use anyhow::{Result, ensure};
use documents::Chart;
use projections_extractor_kubernetes_rendering::helm_template;
use projections_extractor_sdk::{Context, extraction, globs, strings, text};
use serde_json::{Value, json};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "kubernetes-resources";

/// The vocabulary every extraction declares, defined in `docs/models/infrastructure-model.md`.
pub const VOCABULARY: &str = "infrastructure/v0";

/// The files read when `inputs.paths` names none.
pub const DEFAULT_PATHS: [&str; 2] = ["**/*.yaml", "**/*.yml"];

/// What the reader always leaves out, listed in `metadata.limitations`.
pub const LIMITATIONS: [&str; 4] = [
    "This is what the manifests declare, not what a cluster runs: defaults the API server fills in, admission changes, controllers' own objects and drift aren't shown.",
    "A Helm chart is rendered only when inputs.helm names it, and Kustomize overlays aren't: render those to a file and set inputs.renderedManifestsPath to read them.",
    "A Secret's values are never shown, so a change to one alone doesn't show; literals under secret-sounding names are replaced too.",
    "A text of several lines, or a very long one, reads as its size and digest.",
];

/// The `architecture/v0` extraction `pipeline` make of `manifests`, whose objects that name no namespace are in
/// `namespace` when it is given, and what was skipped reading them.
pub fn extract(manifests: &[Manifest], namespace: Option<&str>, pipeline: Pipeline) -> Result<(Value, Vec<String>)> {
    pipeline.check()?;
    let (objects, skipped) = documents::read(manifests, namespace)?;
    let mut cluster = Cluster::new(objects);
    cluster.settle(&documents::unstable(manifests, namespace)?);
    pipeline.run(&mut cluster)?;
    Ok((cluster.into_extraction(&skipped), skipped))
}

/// What Helm renders from the chart the inputs name, if they name one the revision has.
fn chart(cx: &Context, inputs: &Value, files: &[String]) -> Result<Option<Manifest>> {
    let Some(rendered) = helm_template(cx, inputs)? else {
        return Ok(None);
    };
    let path = inputs["helm"]["chart"].as_str().unwrap_or_default();
    let path = path.trim_start_matches("./").trim_end_matches('/');
    let directory = if matches!(path, "" | ".") {
        String::new()
    } else {
        format!("{path}/")
    };
    let file = format!("{directory}Chart.yaml");
    let chart = Chart {
        again: rendered.again(cx)?,
        // A packaged chart is one file.
        file: if files.contains(&file) { file } else { path.to_owned() },
        files: files.iter().filter(|file| file.starts_with(&directory)).cloned().collect(),
        directory,
    };
    Ok(Some(Manifest::helm(rendered.label, rendered.text, chart)))
}

/// The manifests the definition's inputs select at the revision `cx` examines, and what selecting them skipped.
fn manifests(cx: &Context) -> Result<(Vec<Manifest>, Vec<String>)> {
    let inputs = &cx.definition()["inputs"];
    let given = |name: &str| inputs.get(name).filter(|value| !value.is_null());
    if let Some(path) = given("renderedManifestsPath") {
        ensure!(
            given("paths").is_none() && given("exclude").is_none() && given("helm").is_none(),
            "inputs.renderedManifestsPath names the one file to read, so inputs.paths, inputs.exclude and inputs.helm don't apply"
        );
        let path = text(path, "inputs.renderedManifestsPath")?;
        if !cx.subject_exists(path)? {
            return Ok((vec![], vec![]));
        }
        return Ok((vec![Manifest::rendered(path, cx.read_source(path)?)], vec![]));
    }
    let files = cx.files()?;
    let mut read: Vec<Manifest> = chart(cx, inputs, files)?.into_iter().collect();
    // With a chart, files are read only when `paths` selects them.
    if given("helm").is_some() && given("paths").is_none() {
        return Ok((read, vec![]));
    }
    let include = match given("paths") {
        Some(paths) => {
            let patterns = strings(paths, "inputs.paths")?;
            ensure!(!patterns.is_empty(), "inputs.paths must name at least one glob");
            for pattern in &patterns {
                cx.subject_matches(pattern, files)?;
            }
            globs(Some(paths), "inputs.paths")?
        }
        None => {
            cx.subject_matches_any(&DEFAULT_PATHS, files)?;
            globs(Some(&json!(DEFAULT_PATHS)), "default paths")?
        }
    };
    let exclude = globs(given("exclude"), "inputs.exclude")?;
    let mut templates = 0;
    for file in files {
        if !include.iter().any(|glob| glob.is_match(file)) || exclude.iter().any(|glob| glob.is_match(file)) {
            continue;
        }
        if in_chart_templates(file, files) {
            templates += 1;
            continue;
        }
        let source = cx.read_source(file)?;
        if source.contains("apiVersion") {
            read.push(Manifest::selected(file, source));
        }
    }
    let mut skipped = vec![];
    if templates > 0 {
        let noun = if templates == 1 { "file" } else { "files" };
        skipped.push(format!(
            "{templates} {noun} in Helm charts' templates directories, which aren't manifests until they're rendered"
        ));
    }
    Ok((read, skipped))
}

/// The extraction `compose()` makes of the manifests the definition selects, at the revision `cx` examines: absent,
/// without resources, when the revision has none of them. What was skipped is a limitation and a diagnostic.
pub fn collect(cx: &Context, compose: impl FnOnce() -> Pipeline) -> Result<Value> {
    // The composition is checked before anything is read, so a manifest that can't be read doesn't hide its failure.
    let pipeline = compose();
    pipeline.check()?;
    let inputs = &cx.definition()["inputs"];
    // Helm installs what names no namespace into the release's.
    let namespace = [
        (&inputs["namespace"], "inputs.namespace"),
        (&inputs["helm"]["namespace"], "inputs.helm.namespace"),
    ];
    let namespace = namespace.into_iter().find(|(value, _)| !value.is_null());
    let namespace = namespace.map(|(value, label)| text(value, label)).transpose()?;
    let (manifests, unread) = manifests(cx)?;
    let (mut extraction, skipped) = extract(&manifests, namespace, pipeline)?;
    for note in &unread {
        if let Some(limitations) = extraction["metadata"]["limitations"].as_array_mut() {
            limitations.push(json!(format!("Skipped {note}.")));
        }
    }
    for note in unread.iter().chain(&skipped) {
        cx.diagnose(&format!("Skipped {note}"));
    }
    Ok(extraction)
}

/// Runs `compose()` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]). The built-in is `main(defaults)`.
pub fn main(compose: impl FnOnce() -> Pipeline) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| collect(cx, compose))
}

/// An `architecture/v0` extraction in the infrastructure vocabulary, of configuration rather than a plan.
pub(crate) fn infrastructure(entities: Vec<Value>, relationships: Vec<Value>, metadata: Value) -> Value {
    let mut value = extraction("architecture/v0", entities, relationships, Some(metadata));
    value["vocabularies"] = json!([VOCABULARY]);
    value
}

#[cfg(test)]
mod tests;
