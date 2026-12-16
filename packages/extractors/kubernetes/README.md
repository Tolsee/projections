---
description: "The core of kubernetes-resources, public so a team composes its own cluster conventions on top"
---

# Kubernetes

The core of the [`kubernetes-resources`](../kubernetes-resources/README.md)
built-in, public so a team can add its own conventions without forking it. The
built-in is its default composition:

```rust
projections_extractor_kubernetes::collect(cx, defaults)
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`. It uses the
[Rust extractor SDK](../sdk/README.md). Add both from this repository at the
release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-kubernetes = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `Object` is one Kubernetes object as its manifest writes it (`value`), the
  `namespace` it is in and where it was read. `is(kind)` asks whether it is
  Kubernetes' own kind, in whichever API version; a custom resource in a
  `.k8s.io` group isn't.
- `object_id` gives the ID of an object's resource.
- `values` gives an object's fields by path, with its secrets replaced.
- `extract(manifests, namespace, passes)` runs a composition over manifests'
  text, and `collect(cx, compose)` over those the definition selects at the
  examined revision, as the built-in does.

## Passes

A `Pass` is a named step over the `Cluster` passes share, whose `resources` are
read from the manifests first. `defaults()` is, in order:

| Pass         | What it adds                                                                                                   |
| ------------ | -------------------------------------------------------------------------------------------------------------- |
| `namespaces` | Each namespace as a boundary around its objects, declared or not.                                              |
| `networking` | References from an Ingress to its Services and TLS Secrets, and from a Service to the workloads it selects.    |
| `workloads`  | References from a workload to the ConfigMaps, Secrets, volume claims and ServiceAccount its pods run with.     |
| `scaling`    | References from a HorizontalPodAutoscaler to what it scales.                                                   |
| `access`     | References from a RoleBinding or ClusterRoleBinding to its role and the ServiceAccounts it grants the role to. |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.

A `Resource` is an `architecture/v0` entity and the `object` it was read from.
`Cluster::refer` adds references: several from one resource to another are one
relationship, and one to an object no manifest declares is only counted.
`Cluster::resource(id)` finds a resource, and `Cluster::remove(id)` removes one
with its relationships, and with what it contains when it is a namespace.

## Extending

A team's conventions are passes of their own. This one reads an owner annotation
as a field, and refers a custom resource to the Secret it creates:

```rust
use projections_extractor_kubernetes::{PASS_ACCESS, Pass, Reference, defaults, object_id};

fn conventions() -> Pass {
    Pass::new("conventions", |cluster| {
        let mut creates = vec![];
        for resource in &mut cluster.resources {
            let Some(object) = &resource.object else { continue };
            if object.kind() == "VaultSecret"
                && let Some(target) = object.value["spec"]["target"].as_str()
            {
                creates.push(Reference {
                    from: object.id(),
                    to: object_id("", "Secret", object.namespace.as_deref(), target),
                    attribute: "spec.target".into(),
                });
            }
            if let Some(owner) = object.annotation("example.com/owner") {
                resource.entity["data"]["owner"] = owner.into();
            }
        }
        cluster.refer(creates);
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_kubernetes::main(|| defaults().after(PASS_ACCESS, [conventions()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these conventions on top of the default and checks that
everything else is as the built-in reads it.

## Tests

```sh
cargo test -p projections-extractor-kubernetes
```
