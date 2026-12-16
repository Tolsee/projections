---
description: "The core of workspace-dependencies, public so a team composes its own workspace conventions on top"
---

# Node workspace

`projections-extractor-node-workspace` is the core of the
[`workspace-dependencies`](../workspace-dependencies/README.md) built-in, public
so a team can encode its own conventions on top of it rather than fork it. The
built-in is this crate's default composition:

```rust
projections_extractor_node_workspace::extract(cx, projections_extractor_node_workspace::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_node_workspace::main(defaults().after(PASS_GRAPH, [layers()]))
}
```

It reads manifests and lockfiles itself, running nothing, and uses the
[Rust extractor SDK](../sdk/README.md). Add it from this repository at the
release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-node-workspace = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

The [`workspace-dependencies` README](../workspace-dependencies/README.md)
describes what is read and how: package managers, workspace patterns, lockfiles,
sources and the model. What a pass works with is public:

- `Dependencies` is what the passes build: the workspace root (`base`), the
  package manager (`Manager`), the `workspace`, then the `entities`,
  `relationships` and `metadata` of the extraction.
- A `Workspace` is the workspace's packages, the root first: each a `Package`
  with its `directory`, `manifest_path`, parsed `manifest` and where each of its
  keys is (`lines`), and `package_ids`, each package's entity ID, with `by_id`
  from an entity ID to its package.
- `Dependencies::package(id)` is the workspace package entity `id` is drawn
  from; `None` for an installed package.
- `unsupported_lockfile(definition, read)` says why a lockfile's version can't
  be read, as `projections doctor` and `explore` use it.

## Passes

`defaults()` runs these passes over `Dependencies`, in order:

| Pass                           | What it does                                                                                                                                                                                                                             |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `workspace` (`PASS_WORKSPACE`) | Reads `inputs.root` and the root `package.json`, finds the package manager and the lockfile it reads, and reads the workspace's packages as it selects them. A revision without the root manifest is absent, and later passes do nothing |
| `lockfile` (`PASS_LOCKFILE`)   | Parses the lockfile, with the registries the repository's configuration names                                                                                                                                                            |
| `graph` (`PASS_GRAPH`)         | Draws each workspace package, what each declares as the lockfile resolves it, and what the lockfile installs for them, transitively                                                                                                      |

`Passes` puts a pass of a team's own `before` or `after` a named one, `replace`s
one or runs `without` one; a composition naming a pass it lacks fails, listing
the passes it has. `extract(cx, passes)` runs a composition and writes the
extraction, `main(passes)` runs it as an extractor process.

## Extending

A team's conventions are passes after `graph`. They read each workspace package
entity's manifest (`Dependencies::package`) for what the team records there, and
annotate, group or relate it. This one draws the architectural layer each
package's manifest records under `shop.layer`:

```rust
use projections_extractor_node_workspace::{PASS_GRAPH, Pass, defaults};
use serde_json::json;

fn main() -> std::process::ExitCode {
    let layers = Pass::new("layers", |dependencies| {
        let mut layers = Vec::new();
        for entity in &dependencies.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            if let Some(layer) = dependencies.package(id).and_then(|package| package.manifest["shop"]["layer"].as_str()) {
                layers.push((id.to_owned(), layer.to_owned()));
            }
        }
        for (id, layer) in layers {
            if let Some(entity) = dependencies.entities.iter_mut().find(|entity| entity["id"] == id.as_str()) {
                entity["data"]["layer"] = json!(layer);
            }
        }
        Ok(())
    });
    projections_extractor_node_workspace::main(defaults().after(PASS_GRAPH, [layers]))
}
```

Every package and dependency keeps its ID, so a comparison with the built-in's
extraction lines up. `tests/extend.rs` is this extension's conformance test: it
checks what it adds, that the rest is unchanged, and that a composition naming a
pass it lacks fails.

## Tests

`cargo test -p projections-extractor-node-workspace` runs the lockfile, pattern,
registry, source and resolution rules' unit tests and the conformance test
(`tests/extend.rs`). The built-in's own tests, with its fixtures and golden
outputs, are in
[`workspace-dependencies`](../workspace-dependencies/README.md#tests).
