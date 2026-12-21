//! Renders Kubernetes manifests with the user's own `helm` or `kustomize`, for the extractors that read them
//! (`kubernetes-resources`, `tetragon-policies`): without a shell, in the examined revision, and only with trust,
//! because a chart's post-renderers and a kustomization's plugins run code. Nothing is installed or downloaded, and
//! Helm is given empty directories in place of the user's own cache, settings and plugins.

use anyhow::{Context as _, Result};
use projections_extractor_sdk::{Context, Program, Scratch, path, relevance, strings, text};
use serde_json::Value;

/// What a tool wrote.
pub struct Rendered {
    /// The command that rendered it, without its options: `helm template deploy/shop`.
    pub label: String,
    /// The manifests' YAML.
    pub text: String,
    argv: Vec<String>,
    purpose: &'static str,
    homes: &'static [(&'static str, bool)],
}

/// Where Helm keeps its cache, its settings, its repositories, its registry logins and its plugins: the user's own,
/// which are no part of a revision. Each names a directory (`true`) or a file, and Helm's more particular variables
/// are set as well as its homes, so one the definition grants doesn't lead back to the user's own.
const HELM_HOMES: &[(&str, bool)] = &[
    ("HELM_CACHE_HOME", true),
    ("HELM_CONFIG_HOME", true),
    ("HELM_DATA_HOME", true),
    ("HELM_PLUGINS", true),
    ("HELM_REPOSITORY_CACHE", true),
    ("HELM_REPOSITORY_CONFIG", false),
    ("HELM_REGISTRY_CONFIG", false),
];

impl Rendered {
    fn run(cx: &Context, label: String, argv: Vec<String>, purpose: &'static str, homes: &'static [(&'static str, bool)]) -> Result<Self> {
        let rendered = Rendered {
            label,
            text: String::new(),
            argv,
            purpose,
            homes,
        };
        Ok(Rendered {
            text: rendered.again(cx)?,
            ..rendered
        })
    }

    /// What the same command writes when it runs again: where it differs, the output isn't the revision's alone.
    /// Each run has new, empty directories for the tool's own homes, and files there that don't exist, removed after it.
    pub fn again(&self, cx: &Context) -> Result<String> {
        let command = cx.tool(&self.argv[0]).args(&self.argv[1..]).dir(cx.root()).purpose(self.purpose);
        if self.homes.is_empty() {
            return Ok(command.run()?.stdout);
        }
        // The run's own homes replace what the definition grants under any spelling: Windows reads `helm_plugins` and
        // `HELM_PLUGINS` as one variable, and would keep whichever came last.
        let mut environment = cx.environment(&cx.granted()?);
        environment.retain(|name, _| !self.homes.iter().any(|(home, _)| home.eq_ignore_ascii_case(name)));
        let mut scratch = None;
        {
            let directory = &scratch.insert(Scratch::temporary("helm")?).0;
            for (home, is_directory) in self.homes {
                let path = directory.join(home.to_ascii_lowercase());
                if *is_directory {
                    std::fs::create_dir(&path).with_context(|| format!("Cannot create {}", path.display()))?;
                }
                environment.insert((*home).to_owned(), path.to_string_lossy().into_owned());
            }
        }
        Ok(command.env_clear().envs(environment).run()?.stdout)
    }
}

/// `name` of `inputs`, when it is given.
fn given<'a>(inputs: &'a Value, name: &str) -> Option<&'a Value> {
    inputs.get(name).filter(|value| !value.is_null())
}

/// The text `name` of `settings`, the input `label`, when it is given.
fn field(settings: &Value, name: &str, label: &str) -> Result<Option<String>> {
    given(settings, name)
        .map(|value| text(value, &format!("{label}.{name}")).map(str::to_owned))
        .transpose()
}

/// `relative` as the tool is given it, once it is known to stay inside the repository: the checked path from the
/// repository's root, behind `./` so that no name reads as an option or as a URL to fetch.
fn inside(cx: &Context, relative: &str) -> Result<String> {
    // No tool is given a name with a line break or another control character, which it may read only part of.
    anyhow::ensure!(
        !relative.chars().any(char::is_control),
        "A path to render may not have a control character: {relative:?}"
    );
    let checked = path(cx.root(), relative, false, false)?;
    let within = checked.strip_prefix(cx.root()).ok().and_then(|within| within.to_str());
    let within = within.with_context(|| format!("Cannot name {relative} for the tool"))?;
    let within = within.replace(std::path::MAIN_SEPARATOR, "/");
    // Helm trims the chart it is given, so a name with space around it would be checked as one path and read as
    // another: neither the name as written nor any folder of the checked path may have it (`charts/app /` is checked
    // as `charts/app `).
    anyhow::ensure!(
        relative.trim() == relative && within.split('/').all(|part| part.trim() == part),
        "A path to render may not have a name that begins or ends with white space: {relative:?}"
    );
    Ok(format!("./{within}"))
}

/// That the name `value`, `inputs.helm.{name}`, is one Kubernetes accepts (lowercase letters, digits and `-`, and `.`
/// between such parts where `dotted`, in at most `limit` characters), so it can't be read as an option.
fn named(value: &str, name: &str, limit: usize, dotted: bool) -> Result<String> {
    let part = |part: &str| {
        let plain = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let bytes = part.as_bytes();
        bytes.first().is_some_and(plain) && bytes.last().is_some_and(plain) && bytes.iter().all(|byte| plain(byte) || *byte == b'-')
    };
    let valid = value.len() <= limit && if dotted { value.split('.').all(part) } else { part(value) };
    anyhow::ensure!(
        valid,
        "inputs.helm.{name} must be lowercase letters, digits and -{}, starting and ending with a letter or digit, in at most {limit} characters",
        if dotted { " or ." } else { "" }
    );
    Ok(value.to_owned())
}

/// `inputs.helm` as an extractor read it: the chart's directory, and each other field when it is given.
pub struct Chart<'a> {
    pub chart: &'a str,
    /// `helmPath`, by default `helm`.
    pub helm_path: Option<&'a str>,
    /// `releaseName`, by default `release`.
    pub release_name: Option<&'a str>,
    pub namespace: Option<&'a str>,
    /// `values`: the values files, of which those the revision has are given to Helm.
    pub values: &'a [String],
}

/// `helm template` of the chart `inputs.helm` names (`{chart, values?, releaseName?, namespace?, helmPath?}`): see
/// [`render_chart`]. `None` without that input too.
pub fn helm_template(cx: &Context, inputs: &Value) -> Result<Option<Rendered>> {
    let Some(helm) = given(inputs, "helm") else {
        return Ok(None);
    };
    cx.require_trust()?;
    let chart = field(helm, "chart", "inputs.helm")?.context("inputs.helm.chart is required")?;
    let values = given(helm, "values")
        .map(|files| strings(files, "inputs.helm.values"))
        .transpose()?
        .unwrap_or_default();
    let (helm_path, release_name) = (field(helm, "helmPath", "inputs.helm")?, field(helm, "releaseName", "inputs.helm")?);
    let namespace = field(helm, "namespace", "inputs.helm")?;
    render_chart(
        cx,
        &Chart {
            chart: &chart,
            helm_path: helm_path.as_deref(),
            release_name: release_name.as_deref(),
            namespace: namespace.as_deref(),
            values: &values,
        },
    )
}

/// `helm template` of `chart`, with the values files the revision has; `None` when the revision has no such chart
/// (before it was added).
pub fn render_chart(cx: &Context, chart: &Chart<'_>) -> Result<Option<Rendered>> {
    cx.require_trust()?;
    let present = cx.subject_exists(chart.chart)?;
    // Every values file the revision lacks is recorded as missing, whether or not it has the chart.
    let mut values = vec![];
    for file in chart.values {
        // Helm reads `--values a,b` as two files, and only the first would be the checked one.
        anyhow::ensure!(!file.contains(','), "inputs.helm.values may not name a file with a comma: {file}");
        // It reads the name only up to a line break too.
        anyhow::ensure!(
            !file.chars().any(char::is_control),
            "inputs.helm.values may not name a file with a control character: {file:?}"
        );
        if cx.input_exists(file)? {
            values.extend(["--values".into(), inside(cx, file)?]);
        }
    }
    if !present {
        return Ok(None);
    }
    let release = chart.release_name.map(|name| named(name, "releaseName", 53, true)).transpose()?;
    let mut argv = vec![
        chart.helm_path.unwrap_or("helm").to_owned(),
        "template".into(),
        release.unwrap_or_else(|| "release".into()),
        inside(cx, chart.chart)?,
        "--skip-tests".into(),
    ];
    if let Some(namespace) = chart.namespace {
        argv.extend(["--namespace".into(), named(namespace, "namespace", 63, false)?]);
    }
    argv.extend(values);
    let label = format!("helm template {}", chart.chart);
    Rendered::run(cx, label, argv, "Rendering the chart's manifests", HELM_HOMES).map(Some)
}

/// `kustomize build` of the kustomization `inputs.kustomize` names (`{path, kustomizePath?}`): see
/// [`render_kustomization`]. `None` without that input too.
pub fn kustomize_build(cx: &Context, inputs: &Value) -> Result<Option<Rendered>> {
    let Some(kustomize) = given(inputs, "kustomize") else {
        return Ok(None);
    };
    cx.require_trust()?;
    let directory = field(kustomize, "path", "inputs.kustomize")?.context("inputs.kustomize.path is required")?;
    let program = field(kustomize, "kustomizePath", "inputs.kustomize")?;
    render_kustomization(cx, &directory, program.as_deref())
}

/// `kustomize build` of `directory` with the `kustomize` at `program` (by default the one on the path); `None` when
/// the revision has no such directory.
pub fn render_kustomization(cx: &Context, directory: &str, program: Option<&str>) -> Result<Option<Rendered>> {
    cx.require_trust()?;
    if !cx.subject_exists(directory)? {
        return Ok(None);
    }
    let argv = vec![program.unwrap_or("kustomize").to_owned(), "build".into(), inside(cx, directory)?];
    let label = format!("kustomize build {directory}");
    Rendered::run(cx, label, argv, "Rendering the kustomization's manifests", &[]).map(Some)
}

/// The `helm` that `inputs` run, if they name a chart, which `projections doctor` and `explore` check is installed.
pub fn helm_program(inputs: &Value) -> Option<Program> {
    program(
        inputs,
        "helm",
        "helmPath",
        "helm.helmPath",
        "install Helm (https://helm.sh/docs/intro/install/)",
    )
}

/// The `kustomize` that `inputs` run, if they name a kustomization.
pub fn kustomize_program(inputs: &Value) -> Option<Program> {
    program(
        inputs,
        "kustomize",
        "kustomizePath",
        "kustomize.kustomizePath",
        "install kustomize (https://kubectl.docs.kubernetes.io/installation/kustomize/)",
    )
}

fn program(inputs: &Value, name: &str, path: &str, input: &'static str, install: &'static str) -> Option<Program> {
    let program = given(inputs, name)?.get(path).and_then(Value::as_str).unwrap_or(name);
    Some(Program {
        input: Some(input),
        ..Program::fixed(program, install)
    })
}

/// The relevance hints of what `inputs` render: the chart or kustomization, and the chart's values files.
pub fn relevance(inputs: &Value) -> Vec<String> {
    let mut hints: Vec<String> = [("helm", "chart"), ("kustomize", "path")]
        .iter()
        .filter_map(|(tool, directory)| relevance::path(&inputs[*tool], directory))
        .collect();
    hints.extend(relevance::named(&inputs["helm"], &["values"]));
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    use projections_extractor_sdk::{Output, testing};
    use serde_json::json;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    #[test]
    fn helm_runs_with_empty_homes_of_its_own_that_are_removed_after_it() {
        let root = Scratch::temporary("rendering-test").unwrap();
        std::fs::create_dir(root.0.join("chart")).unwrap();
        std::fs::write(root.0.join("chart/Chart.yaml"), "name: chart\n").unwrap();
        let seen = Arc::new(Mutex::new(Vec::<Vec<PathBuf>>::new()));
        let recorded = seen.clone();
        let inputs = json!({"helm": {"chart": "chart"}});
        let execution = json!({"environment": ["HELM_REPOSITORY_CONFIG", "helm_plugins"]});
        let definition = json!({"id": "p", "extractor": "kubernetes-resources", "inputs": inputs, "execution": execution});
        let cx = testing::trusted(&root.0, definition)
            .with_files(vec!["chart/Chart.yaml".into()])
            // A variable the definition grants is still the run's own, not the user's.
            .with_environment(BTreeMap::from([
                ("HELM_REPOSITORY_CONFIG".into(), "the-users-own/repositories.yaml".into()),
                ("helm_plugins".into(), "the-users-own/plugins".into()),
            ]))
            .with_tools(move |call| {
                let homes: Vec<PathBuf> = HELM_HOMES.iter().map(|(home, _)| PathBuf::from(&call.environment[*home])).collect();
                for (home, (_, is_directory)) in homes.iter().zip(HELM_HOMES) {
                    let empty = if *is_directory {
                        home.is_dir() && std::fs::read_dir(home).unwrap().next().is_none()
                    } else {
                        !home.exists() && home.parent().is_some_and(|parent| parent.is_dir())
                    };
                    assert!(empty, "{}", home.display());
                    assert!(!home.starts_with(call.cwd), "outside the examined revision");
                }
                let own = |name: &String| HELM_HOMES.iter().any(|(home, _)| home.eq_ignore_ascii_case(name));
                assert_eq!(
                    call.environment.keys().filter(|name| own(name)).count(),
                    HELM_HOMES.len(),
                    "one of each"
                );
                recorded.lock().unwrap().push(homes);
                Ok(Output {
                    stdout: String::new(),
                    stderr: String::new(),
                })
            });
        let rendered = helm_template(&cx, &inputs).unwrap().unwrap();
        rendered.again(&cx).unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_ne!(seen[0], seen[1], "each run has its own");
        assert!(seen.iter().flatten().all(|home| !home.exists()));
    }
}
