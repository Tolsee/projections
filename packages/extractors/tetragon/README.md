---
description: "The core of tetragon-policies, public so a team composes its own conventions on top"
---

# Tetragon

`projections-extractor-tetragon` is the core of the
[`tetragon-policies`](../tetragon-policies/README.md) built-in, public so a team
can encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_tetragon::extract(cx, projections_extractor_tetragon::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_tetragon::main(defaults().after(PASS_POLICIES, [owners()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-tetragon = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `sources(root, files, definition, cx)` finds the manifests to read: an already
  rendered file, a chart or kustomization rendered with the user's own `helm` or
  `kustomize` (with trust), or the YAML files the globs select that mention
  `TracingPolicy`. Each is a `Source` with its `label`, `text` and whether a
  glob selected it. `matching` reads a definition's globs.
- `read(cx, model, sources, crds, namespace)` adds every policy in the sources
  to a `Model`, skipping (and recording) broken ones in files a glob selected;
  `add(model, document, namespace)` adds one `Document`. The `Model` holds the
  policy, probe, hook and subject entities, the relationships, the limitations,
  each policy's `Workloads` scope (after Tetragon's filtering truth table), the
  `Site` of each selector's actions, and each policy's resource as declared, in
  `resources`, by policy ID.
- `Crds::read` reads the repository's policy CRDs, and `Crds::violations` checks
  a policy against their structural schema.
- `agent`, `kernels` and `workloads` add the deployment facts: the Tetragon
  agent from its Helm values, the kernel profiles of the nodes, and the
  workloads (of the `WorkloadKind`s given; `workload_kinds()` is Kubernetes'
  own) that each policy covers.
- `selector`, `matches`, `selector_terms` and `selector_json` read, test and
  describe Kubernetes label selectors as `Requirement`s; `syscall`,
  `function_category`, `function_stability` and `tracepoint_category` classify
  hooks; `Terms` builds the prose-with-code text the model shows.

The built-in's entity IDs start with `policy:`, `probe:`, `selector:`, `hook:`,
`subject:`, `agent:`, `kernel:` and `workload:`, and its relationship IDs with
their kind (`covers:`, `applies-to:`, …). An item a pass adds uses an ID prefix
of its own (`team:`), so it never collides with the built-in's.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), the `namespace`, the `sources` and whether the policy set is
`present`, the `crds`, the `model`, the sources `read`, the `workload_kinds`,
and more `metadata`. `defaults()` is, in order:

| Pass        | What it does                                                                                                 |
| ----------- | ------------------------------------------------------------------------------------------------------------ |
| `sources`   | Finds the manifests: `inputs.renderedManifestsPath`, `inputs.helm` or `inputs.kustomize`, or `inputs.paths`. |
| `crds`      | Reads the policy CRDs `inputs.crdPath` names.                                                                |
| `policies`  | Reads every policy into the model, checked against the CRDs.                                                 |
| `agent`     | Adds the agent from `inputs.agentValuesPath`, and the policies its settings stop.                            |
| `kernels`   | Adds the kernel profiles from `inputs.kernelProfilesPath`, and what in the policies they can't load.         |
| `workloads` | Adds the workloads of `workload_kinds` that `inputs.workloadPaths` selects, and which policies cover them.   |

An absent policy set gains no deployment facts. Compose with `before`, `after`,
`replace` and `without`, by pass name. A composition that names a pass it
doesn't have fails, naming the passes it has. Read the policies' resources, or
annotate their entities, after `policies`; change `workload_kinds` before
`workloads`.

## Extending

Teams name a policy's owner in an annotation, and platforms run services as
resources of their own. These passes show each policy's
`security.example.com/owner` annotation as its owner, and read the platform's
`Microservice` resources, whose pod template is `spec.pod`, as workloads:

```rust
use projections_extractor_tetragon::{PASS_POLICIES, PASS_WORKLOADS, Pass, WorkloadKind, defaults};

/// A policy's `security.example.com/owner` annotation names the team that owns it.
fn owners() -> Pass {
    Pass::new("owners", |database| {
        let model = &mut database.model;
        for entity in model.entities.iter_mut().filter(|entity| entity["kind"] == "policy") {
            let id = entity["id"].as_str().unwrap_or_default();
            let annotations = &model.resources[id]["metadata"]["annotations"];
            if let Some(owner) = annotations["security.example.com/owner"].as_str() {
                entity["data"]["owner"] = owner.into();
            }
        }
        Ok(())
    })
}

/// The platform's `Microservice` resources run pods from `spec.pod`.
fn microservices() -> Pass {
    Pass::new("microservices", |database| {
        database.workload_kinds.push(WorkloadKind::new("Microservice", &["spec", "pod"]));
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    let passes = defaults().after(PASS_POLICIES, [owners()]).before(PASS_WORKLOADS, [microservices()]);
    projections_extractor_tetragon::main(passes)
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that the
annotated policy gains its owner, that the `Microservice` is a workload the
policies selecting its pods cover, and that the extraction is otherwise the
built-in's.

## Tests

```sh
cargo test -p projections-extractor-tetragon
```

The built-in's output, pinned on its fixtures, is
[`tetragon-policies`](../tetragon-policies/README.md#tests)' test.
