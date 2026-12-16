---
description: "Tetragon tracing policies' hooks and effects (architecture/v0)"
---

# Tetragon policies — `architecture/v0`

`tetragon-policies` reads Tetragon
[`TracingPolicy` and `TracingPolicyNamespaced`](https://tetragon.io/docs/concepts/tracing-policy/)
resources checked into a repository and describes which hooks they attach to,
under which conditions they act, what they do (observe, deny, kill) and which
workloads they apply to. It writes the shared
[runtime policy model](../../../docs/models/runtime-policy-model.md), which the
[`runtime-policy` renderer](../../renderers/runtime-policy/README.md) presents.
Add the [runtime policy comparator](../../comparators/runtime-policy/README.md)
to have changes interpreted (newly enforced, scope broadened, coverage lost).

```json
{
  "id": "runtime-policies",
  "title": "Runtime security policies",
  "extractor": "tetragon-policies",
  "renderer": "runtime-policy",
  "inputs": {"paths": ["deploy/tetragon/**/*.yaml"]}
}
```

<!-- prettier-ignore -->
| Input | Meaning |
| --- | --- |
| `paths` | Globs selecting YAML files. Default: every `.yaml` and `.yml` file (none when `helm` or `kustomize` is set). A file is parsed only if it mentions `TracingPolicy`; other documents in it (a `ConfigMap`, say) are ignored. An explicit glob that matches no file is listed in `missingInputs`; when none matches, the policy set is absent. `paths: []` is an error |
| `exclude` | Globs to skip |
| `namespace` | The namespace of `TracingPolicyNamespaced` resources and workloads that name none; otherwise namespaced policies apply to "the namespace the policy is applied to" and workloads to `default` |
| `renderedManifestsPath` | One file of already rendered manifests (for example `helm template` output that CI wrote) to read instead of everything else |
| `helm` | `{chart, values?, releaseName?, namespace?, helmPath?}`: render a chart in the repository with `helm template` (**requires trust**) |
| `kustomize` | `{path, kustomizePath?}`: render a kustomization in the repository with `kustomize build` (**requires trust**) |
| `crdPath` | A file, or a list of files, holding the `TracingPolicy` CRDs the repository deploys |
| `agentValuesPath` | The values file the repository deploys the Tetragon Helm chart with |
| `kernelProfilesPath` | Kernel profiles of the nodes policies load on (below) |
| `workloadPaths` | Globs selecting Kubernetes workload manifests |

Reading YAML runs nothing and needs **no trust**, so a base-defined projection
can examine an untrusted fork's pull request. Only `helm` and `kustomize` run a
tool: the user's own `helm` or `kustomize`, without a shell, in the examined
revision, never `helm dependency update` or anything that installs. Chart
dependencies must be in the repository (`charts/`). Grant tool settings such as
`HELM_CACHE_HOME` through `execution.environment`. Helm post-renderers and
Kustomize plugins execute code, which is why both need `--trust`.

The built-in is composable: it is the default composition of the public
[`tetragon`](../tetragon/README.md) library's passes, and this crate only
describes it. What a team's annotations say about its policies, and the workload
resources its platform runs services as, are passes it adds in a small custom
extractor; see [Extending](#extending).

## What it reads

- Multi-document YAML streams and `kind: List` items.
- `kprobes`, `fentries`, `tracepoints`, `lsmhooks`, `uprobes` (one probe per
  symbol, offset or address), `usdts` and `loader`.
- `lists`, expanded into one probe per value (`call: list:dups`); generated
  lists (`generated_syscalls`, `generated_ftrace`) stay one `generated` hook,
  because only the running kernel knows their contents.
- `selectorsMacros`, appended to the selectors that name them, as Tetragon does.
- Every selector filter, `matchActions` and `matchReturnActions`, with each
  selector's effect (`enforce`, `respond`, `observe`, `track`, `silent` or
  `unknown`) and whether its enforcement is active or elided by
  `policy-mode: monitor`.
- Workload scope (`podSelector`, `containerSelector`, `hostSelector`, the
  namespace and per-selector `matchWorkloads`) after Tetragon's
  [filtering truth table](https://tetragon.io/docs/concepts/tracing-policy/k8s-filtering/#filtering-semantics),
  and `nodeSelector`.

Fields it doesn't model are kept in `data.unmodelled` and listed in the
extraction's limitations, so a newer Tetragon is read without failing and a
change to a new field is still reported. An unknown action makes its selector's
effect `unknown`. `${…}` placeholders, as in Tetragon's own `envsubst` examples,
are read as literal text and the policy is marked `templated`. `matchCEL` is
shown as text.

## Deployment facts

Optional inputs read more files from the repository, never a cluster, and add
what changes what a policy means in practice. Each is described in the
[model](../../../docs/models/runtime-policy-model.md#deployment-facts).

- **`crdPath`.** Each policy is checked against the structural schema of the
  repository's own copy of the CRDs (types, required fields, enums, patterns,
  limits and unknown fields), so the check follows the Tetragon version the
  repository deploys. Violations become the policy's `data.invalid`, shown as
  warnings, rather than failing the extraction: a pull request that adds an
  invalid policy is exactly what a reviewer should see. CEL rules
  (`x-kubernetes-validations`) aren't evaluated. Projections ships no copy of
  the CRDs.
- **`agentValuesPath`.** A `Tetragon agent` entity with the settings that change
  what policies do, using the chart's defaults: `tetragon.enablePolicyFilter`
  (when off, Tetragon rejects namespace, pod and container filtering, so such
  policies don't load; each gets a finding), `tetragon.enableKeepSensorsOnExit`
  and `tetragonOperator.tracingPolicy.enabled`.
- **`kernelProfilesPath`.** One `kernel` entity per profile, and findings where
  a profile can't support a hook or action: BPF LSM missing or older than 5.7,
  fentry without BTF, a probed function missing from the profile's symbols, and
  `Override` without `CONFIG_BPF_KPROBE_OVERRIDE`, on a function the profile's
  error injection list lacks, or on `security_` functions before 5.7. The format
  is Projections' own:

  ```yaml
  profiles:
    - name: general
      kernel: "6.1"                  # optional
      config:                        # optional; true/false or y/m/n
        CONFIG_BPF_LSM: y
        CONFIG_BPF_KPROBE_OVERRIDE: y
        CONFIG_DEBUG_INFO_BTF: y
      symbols: kernels/general.kallsyms              # optional: /proc/kallsyms or one name per line
      errorInjection: kernels/general.error_injection  # optional: /sys/kernel/debug/error_injection/list
  ```

- **`workloadPaths`.** One `workload` entity per `Deployment`, `StatefulSet`,
  `DaemonSet`, `ReplicaSet`, `Job`, `CronJob` or `Pod`, with its pod template
  labels and containers, and a `covers` relationship from every policy whose
  scope includes it, following Tetragon's own label semantics (including the
  `k8s:io.kubernetes.pod.namespace` label) and container selectors on `name` and
  `repo`. Coverage is `derived`.

## What fails

Rather than guessing, extraction fails on a deployment input that names no CRD,
a malformed values flag or kernel version, workload paths that match nothing, a
`helm` chart or `kustomize` path outside the repository, and `helm` or
`kustomize` without trust.

A policy is read only if it is valid: valid YAML without duplicate keys, fields
of the expected types, a unique identity, no reference to an undefined list or
selector macro, at most five selectors on a probe and three actions on a
selector (Tetragon's
[limits](https://tetragon.io/docs/concepts/tracing-policy/selectors/#limitations)),
no duplicate selector labels, a valid `policy-mode` and label selectors, and no
non-null `hostSelector` in a `TracingPolicyNamespaced`. What happens to one that
isn't depends on where it comes from:

- **Files `paths` selects** (by default every `.yaml` and `.yml` file, so
  documentation and examples too): the policy is skipped and the rest are still
  extracted. A file that isn't valid YAML is skipped whole, as one policy. Of
  two policies with one identity, the first by path, then by position in its
  file, is kept and the later one skipped. The extraction's limitations name up
  to five skipped policies, with their file, line and reason, and count the
  rest; the same text is printed on stderr as a warning. Set `paths` or
  `exclude` to leave such files out.
- **Rendered manifests** (`helm`, `kustomize` or `renderedManifestsPath`): the
  extraction fails, naming the file.

A file selected by `paths` that isn't valid YAML and has no
`kind: TracingPolicy` or `kind: TracingPolicyNamespaced` beside a `cilium.io`
`apiVersion`, at any depth (for example documentation mentioning one), isn't a
policy: it is skipped with only a diagnostic naming the file. One that does
declare a policy but is a template (it contains `{{`) is skipped with advice to
render it in CI and set `renderedManifestsPath`.

## What it can't show

Policies loaded over gRPC or `tetra`, modes changed at run time, whether a
node's kernel has a probed symbol or supports `Override` and BPF LSM, and
whether a selector ever matches. See the
[model](../../../docs/models/runtime-policy-model.md#not-modelled).

## Extending

A team's policies say more than Tetragon reads: an annotation naming the team
that owns a policy, say. Its platform may also run services as resources of its
own, which `workloadPaths` skips because they aren't Kubernetes workloads. A
pass after `policies` reads each policy's resource as it is declared; a pass
before `workloads` teaches the built-in a workload kind and where its pod
template is. The extension is a custom extractor: a small Rust program that runs
the library's `main` with the default composition and your passes. It draws
every policy, hook and workload the built-in draws, under the same IDs, plus
what your passes add:

```rust
use projections_extractor_tetragon::{PASS_POLICIES, PASS_WORKLOADS, Pass, WorkloadKind, defaults};

fn main() -> std::process::ExitCode {
    // A policy's `security.example.com/owner` annotation names the team that owns it.
    let owners = Pass::new("owners", |database| {
        let model = &mut database.model;
        for entity in model.entities.iter_mut().filter(|entity| entity["kind"] == "policy") {
            let id = entity["id"].as_str().unwrap_or_default();
            let annotations = &model.resources[id]["metadata"]["annotations"];
            if let Some(owner) = annotations["security.example.com/owner"].as_str() {
                entity["data"]["owner"] = owner.into();
            }
        }
        Ok(())
    });
    // The platform's `Microservice` resources run pods from `spec.pod`.
    let microservices = Pass::new("microservices", |database| {
        database.workload_kinds.push(WorkloadKind::new("Microservice", &["spec", "pod"]));
        Ok(())
    });
    let passes = defaults().after(PASS_POLICIES, [owners]).before(PASS_WORKLOADS, [microservices]);
    projections_extractor_tetragon::main(passes)
}
```

```json
{
  "id": "runtime-policies",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/runtime-policies/Cargo.toml"],
    "sources": ["tools/runtime-policies"]
  },
  "inputs": { "paths": ["deploy/tetragon/**/*.yaml"], "workloadPaths": ["deploy/apps/*.yaml"] },
  "renderer": "runtime-policy"
}
```

The [`tetragon` README](../tetragon/README.md) describes the core (the policy
model, CRDs, deployment facts and selectors), the passes and what each leaves in
the `Database`, and the example its extension conformance test runs.

## Tests

```sh
cargo test -p projections-extractor-tetragon-policies
```

`tests/output.rs` pins the extraction (or failure) and the diagnostics the
built-in writes for each fixture and input in `tests/fixtures/goldens`, byte for
byte: every fixture, missing inputs, each kind of malformed policy or deployment
file, skipped policies, and Helm and Kustomize with a stand-in tool.

Golden extractions live beside their fixtures in `tests/fixtures`; regenerate
them with `PROJECTIONS_UPDATE_GOLDEN=1`. Helm and Kustomize are tested through a
recording tool runner. To check the fixtures against Tetragon's own published
CRDs, point `PROJECTIONS_TETRAGON_CRDS` at
`pkg/k8s/apis/cilium.io/client/crds/v1alpha1` in a cilium/tetragon checkout:
only the fields and actions invented to test version skew fail. The fixtures
were checked with Tetragon's own validation (`pkg/tracingpolicy.FromYAML`),
apart from the fields and actions deliberately invented to test version skew.
