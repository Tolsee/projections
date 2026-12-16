---
description: "The core of composer-dependencies, public so a team composes its own package conventions on top"
---

# Composer

`projections-extractor-composer` is the core of the
[`composer-dependencies`](../composer-dependencies/README.md) built-in, public
so a team can encode its own package conventions on top of it rather than fork
it. The built-in is this crate's default composition:

```rust
projections_extractor_composer::extract(cx, projections_extractor_composer::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_composer::main(defaults().after(PASS_GRAPH, [layering()]))
}
```

It uses only the [Rust extractor SDK](../sdk/README.md): it reads the revision's
files, with no PHP, no Composer and no network. Add it from this repository at
the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-composer = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `Manifest::parse(path, directory, text)` reads a `composer.json` into a
  `Manifest`: its lowercased `name`, `kind` (`type`), `version`, `require`,
  `require_dev`, `replace` and `provide` (`Requirement`s: name, the name as
  written, constraint), its `path_repositories`, its `vendor_dir`, and the whole
  document as `json`, for what a team records beyond Composer's fields.
  `manifest.evidence(keys)` is evidence at a key's line. `is_platform(name)`
  tells PHP, its extensions and libraries and Composer's APIs from packages.
  `ignored(path)` says whether a manifest is under vendor, node_modules or a
  test fixture directory.
- `Lockfile::parse(path, text)` reads a `composer.lock` into a `Lockfile`: every
  `Locked` package of `packages` and `packages-dev`, with its version,
  requirements, source, reference, path repository directory and line.
  `Lock::new(project, lockfile, projects)` is a project's lockfile with the
  project each path package is.
- `graph(projects, locks)` resolves every requirement (against the requirer's
  lockfile, the repository's own projects through path repositories and
  `replace`, and what locked packages replace or provide, by Composer's
  constraints) and draws a `Graph`: the entities, relationships, unresolved
  requirements and shared names, with which project or locked package each
  entity is drawn from. `project_id(directory)` is a project's entity ID.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), whether the revision is `present`, the `projects` (sorted by
directory), the `skipped` manifests, the `locks`, the `project_ids` and
`packages` drawn, and the `entities`, `relationships` and `metadata`.
`database.project(id)` is the `Manifest` a project's entity is drawn from, and
`database.locked(id)` the `Lock` and `Locked` package a package's entity is.
`defaults()` is, in order:

| Pass        | What it does                                                                                                |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| `projects`  | Finds every `composer.json` under `inputs.root` that isn't excluded or installed, and reads it.             |
| `lockfiles` | Reads the `composer.lock` beside each project.                                                              |
| `graph`     | Resolves each requirement and draws the projects, the packages and what depends on what, with the metadata. |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change the projects or lockfiles before `graph`; annotate what it drew after it.
`extract` sorts the entities and relationships by ID, so a pass may add them in
any order. A revision without a `composer.json` isn't `present`, and its
extraction is absent.

The built-in's IDs are `project:<directory>`, `package:<name>` (with
`@<directory>` for each lockfile's when there are several, or `@unlocked`) and
`<kind>:<from>:<to>` for relationships. Items a pass adds use a prefix of their
own (`team:`, say), so they never collide with the built-in's.

## Extending

A monorepo records each package's architectural layer in its `composer.json`,
under `extra.acme.layer`, and a package may only require packages of its own
layer or a lower one. The built-in draws the requirements but knows nothing of
layers. This pass draws each project's layer and marks a requirement that
reaches up a layer:

```rust
use projections_extractor_composer::{Database, PASS_GRAPH, Pass, defaults};
use serde_json::json;
use std::collections::BTreeMap;

/// The layers, lowest first.
const LAYERS: [&str; 3] = ["domain", "application", "infrastructure"];

fn layer(database: &Database, id: &str) -> Option<usize> {
    let layer = database.project(id)?.json["extra"]["acme"]["layer"].as_str()?;
    LAYERS.iter().position(|known| *known == layer)
}

fn layering() -> Pass {
    Pass::new("acme-layering", |database| {
        let layers: BTreeMap<String, usize> = database
            .project_ids
            .keys()
            .filter_map(|id| Some((id.clone(), layer(database, id)?)))
            .collect();
        for entity in &mut database.entities {
            if let Some(layer) = entity["id"].as_str().and_then(|id| layers.get(id)) {
                entity["data"]["layer"] = json!(LAYERS[*layer]);
            }
        }
        for relationship in &mut database.relationships {
            let from = relationship["from"].as_str().and_then(|id| layers.get(id));
            let to = relationship["to"].as_str().and_then(|id| layers.get(id));
            if let (Some(from), Some(to)) = (from, to)
                && to > from
            {
                relationship["data"]["violation"] = json!(format!("{} requires {}", LAYERS[*from], LAYERS[*to]));
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_composer::main(defaults().after(PASS_GRAPH, [layering()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes this pass on top of the default and checks that the projects
carry their layers and the requirement that reaches up is marked, while every
package, every other relationship and the metadata are the built-in's.

## Tests

```sh
cargo test -p projections-extractor-composer
```

The built-in's output, pinned on its fixtures, is
[`composer-dependencies`](../composer-dependencies/README.md#tests)' test.
