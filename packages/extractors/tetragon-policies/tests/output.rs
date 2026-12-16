//! tetragon-policies' output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and
//! input, byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_sdk::repository_files;
use projections_extractor_sdk::testing::{self, Process};
use projections_extractor_tetragon_policies::collect;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Compares `actual` with the file at `path`, byte for byte, or writes it there with `PROJECTIONS_UPDATE_GOLDEN=1`.
fn golden(path: &Path, actual: &str) {
    if std::env::var("PROJECTIONS_UPDATE_GOLDEN").as_deref() == Ok("1") {
        fs::write(path, actual).unwrap();
        return;
    }
    let expected =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}; set PROJECTIONS_UPDATE_GOLDEN=1 to write it", path.display()));
    assert!(
        expected == actual,
        "{} differs from the output; set PROJECTIONS_UPDATE_GOLDEN=1 to accept:\n{actual}",
        path.display()
    );
}

/// Pins what collecting `root` with `inputs` on `host` writes: the extraction as `<name>.json` (or the failure as
/// `<name>.txt`), and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn pin(name: &str, host: &Process, root: &Path, inputs: Value) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let root = root.canonicalize().unwrap();
    let definition = json!({"id": "runtime-policies", "extractor": "tetragon-policies", "inputs": inputs});
    let cx = host.context(&root, definition).with_files(repository_files(&root).unwrap());
    match testing::extract(&cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
    let diagnostics = cx.diagnostics();
    let file = goldens.join(format!("{name}.diagnostics.txt"));
    if !diagnostics.is_empty() || file.exists() {
        golden(&file, &diagnostics);
    }
}

fn check(name: &str, root: &Path, inputs: Value) {
    pin(name, &Process::new(root), root, inputs);
}

fn inputs(case: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(fixtures().join(case).join("inputs.json")).unwrap()).unwrap()
}

#[test]
fn fixtures_are_pinned() {
    for (case, side) in [
        ("credentials", "before"),
        ("credentials", "after"),
        ("credentials", "monitor"),
        ("deployment", "before"),
        ("deployment", "after"),
        ("library", "repo"),
        ("skipped", "repo"),
    ] {
        check(&format!("{case}-{side}"), &fixtures().join(case).join(side), inputs(case));
    }
    check(
        "deployment-missing",
        &fixtures().join("credentials/after"),
        json!({
            "paths": ["deploy/missing/*.yaml"],
            "agentValuesPath": "deploy/tetragon-values.yaml",
            "kernelProfilesPath": "deploy/kernels/profiles.yaml",
            "workloadPaths": ["deploy/apps/*.yaml"],
            "crdPath": "deploy/crds.yaml",
        }),
    );
    check("credentials-defaults", &fixtures().join("credentials/after"), json!({}));
}

const HEADER: &str = "apiVersion: cilium.io/v1alpha1\nkind: TracingPolicy\nmetadata:\n  name: p\nspec:\n";

#[test]
fn failures_are_pinned() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fs::write(root.join("crd.yaml"), "kind: ConfigMap\n").unwrap();
    fs::write(root.join("values.yaml"), "tetragon:\n  enablePolicyFilter: maybe\n").unwrap();
    fs::write(root.join("kernels.yaml"), "profiles:\n  - name: a\n    kernel: latest\n").unwrap();
    fs::create_dir_all(root.join("apps")).unwrap();
    let deployment =
        "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\nspec:\n  template:\n    metadata:\n      labels: {app: api}\n";
    fs::write(root.join("apps/api.yaml"), format!("{deployment}---\n{deployment}")).unwrap();
    let selector = "        - matchActions: [{action: Post}]\n";
    let cases: Vec<(&str, String, Value)> = vec![
        ("invalid-yaml", format!("{HEADER}  kprobes: [\n"), json!({})),
        ("duplicate-key", format!("{HEADER}  kprobes: []\n  kprobes: []\n"), json!({})),
        ("declared-twice", format!("{HEADER}  kprobes: []\n---\n{HEADER}  kprobes: []\n"), json!({})),
        ("undefined-list", format!("{HEADER}  kprobes:\n    - call: list:missing\n"), json!({})),
        (
            "undefined-macro",
            format!("{HEADER}  kprobes:\n    - call: f\n      selectors:\n        - macros: [nope]\n"),
            json!({}),
        ),
        (
            "selectors",
            format!("{HEADER}  kprobes:\n    - call: f\n      selectors:\n{}", selector.repeat(6)),
            json!({}),
        ),
        (
            "actions",
            format!(
                "{HEADER}  kprobes:\n    - call: f\n      selectors:\n        - matchActions: [{{action: Post}}, {{action: Post}}, {{action: Post}}, {{action: Post}}]\n"
            ),
            json!({}),
        ),
        ("mode", format!("{HEADER}  options: [{{name: policy-mode, value: audit}}]\n"), json!({})),
        (
            "namespaced-host",
            "apiVersion: cilium.io/v1alpha1\nkind: TracingPolicyNamespaced\nmetadata:\n  name: p\n  namespace: n\nspec:\n  hostSelector: {}\n"
                .to_owned(),
            json!({}),
        ),
        ("call", format!("{HEADER}  kprobes:\n    - syscall: true\n"), json!({})),
        (
            "labels",
            format!("{HEADER}  kprobes:\n    - call: f\n      selectors:\n        - label: a\n        - label: a\n"),
            json!({}),
        ),
        ("template", format!("{HEADER}  kprobes:\n    - call: {{{{ .Values.call }}}}\n"), json!({})),
        (
            "boolean",
            format!("{HEADER}  kprobes:\n    - call: f\n      syscall: \"false\"\n"),
            json!({}),
        ),
        ("loader", format!("{HEADER}  loader: {{enabled: true}}\n"), json!({})),
        ("crd", format!("{HEADER}  kprobes: []\n"), json!({"crdPath": "crd.yaml"})),
        ("agent", format!("{HEADER}  kprobes: []\n"), json!({"agentValuesPath": "values.yaml"})),
        ("kernels", format!("{HEADER}  kprobes: []\n"), json!({"kernelProfilesPath": "kernels.yaml"})),
        ("namespace", format!("{HEADER}  kprobes: []\n"), json!({"namespace": 7})),
        ("workloads", format!("{HEADER}  kprobes: []\n"), json!({"workloadPaths": ["apps/*.yaml"]})),
        ("paths-empty", format!("{HEADER}  kprobes: []\n"), json!({"paths": []})),
    ];
    for (name, policy, mut inputs) in cases {
        fs::write(root.join("policy.yaml"), policy).unwrap();
        if inputs.get("paths").is_none() {
            inputs["renderedManifestsPath"] = json!("policy.yaml");
        }
        check(&format!("failure-{name}"), root, inputs);
    }
    // In files a glob selects, broken policies are skipped and recorded, and documentation is skipped.
    fs::write(
        root.join("policy.yaml"),
        format!("{HEADER}  kprobes:\n    - call: f\n---\n{HEADER}  kprobes: []\n"),
    )
    .unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(
        root.join("docs/guide.yaml"),
        "title: Writing a TracingPolicy\nsteps: [\n  - kind: TracingPolicy\n",
    )
    .unwrap();
    fs::write(root.join("broken.yaml"), format!("{HEADER}  kprobes: [\n")).unwrap();
    check("globbed-skipped", root, json!({"paths": ["**/*.yaml"]}));
}

const RENDERED: &str = "# Source: chart/templates/policy.yaml\napiVersion: cilium.io/v1alpha1\nkind: TracingPolicy\nmetadata:\n  name: rendered\nspec:\n  kprobes:\n    - call: sys_ptrace\n---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: x\n";

#[test]
fn rendering_is_pinned() {
    let root = fixtures().join("credentials/after");
    let mut host = Process::new(&root);
    host.runner = Some(Arc::new(|_argv: &[String], _cwd: &Path| {
        Ok(projections_extractor_sdk::Output {
            stdout: RENDERED.to_owned(),
            stderr: String::new(),
        })
    }));
    let helm = json!({"helm": {"chart": "deploy/tetragon", "releaseName": "guard", "namespace": "security",
        "values": ["deploy/tetragon/egress-audit.yaml"]}});
    pin("helm-untrusted", &host, &root, helm.clone());
    host.trusted = true;
    pin("helm", &host, &root, helm);
    pin(
        "kustomize",
        &host,
        &root,
        json!({"kustomize": {"path": "deploy/tetragon"}, "paths": ["deploy/tetragon/egress-audit.yaml"]}),
    );
    pin("helm-outside", &host, &root, json!({"helm": {"chart": "../outside"}}));
    pin("helm-chart-missing", &host, &root, json!({"helm": {"chart": "deploy/missing"}}));
}
