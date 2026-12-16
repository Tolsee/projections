---
description: "The core of cargo-dependencies, public so a team composes its own dependency conventions on top"
---

# Cargo packages

`projections-extractor-cargo-packages` is the core of the
[`cargo-dependencies`](../cargo-dependencies/README.md) built-in, public so a
team can encode its own dependency conventions on top of it rather than fork it.
The built-in is this crate's default composition:

```rust
projections_extractor_cargo_packages::extract(cx, projections_extractor_cargo_packages::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_cargo_packages::main(defaults().before(PASS_GRAPH, [shipped()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add both from this
repository at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-cargo-packages = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `resolve(cx, manifest, program)` runs `cargo metadata` for a workspace (with
  trust), against the `Cargo.lock` the revision holds and never one Git ignores
  (`revision_lockfile`), without installing a toolchain. From Cargo 1.97
  (`LOCKFILE_PATH_SINCE`) it resolves against a scratch copy, so the checkout is
  never written. It returns the metadata and, when the registry chose versions
  at extraction time, a limitation that says so. `requires_trust(inputs)` is the
  built-in's trust rule.
- `model(metadata)` reads `cargo metadata --format-version 1` output with its
  resolve graph into a `Model`: each `Package` (its stable `id`, Cargo's
  `cargo_id`, `name`, `version`, `source`, a local package's workspace-relative
  `place`, and whether it is a workspace `member`), and each `Dependency`
  (`from` and `to` stable IDs, the `name` the dependent uses, and its `kinds`,
  each a `Kind` with a `kind` and an optional `target` condition).
- `package_ids(packages)` gives the stable IDs: `PREFIX` (`cargo`), the name,
  the source without a Git revision (`source_identity`) and the
  semver-compatible line (`compatible_line`), with the full version or the
  directory (`workspace_relative`) when two packages would share one. An
  extension's own items use a prefix of their own, so they never collide.

## Passes

A `Pass` is a named step over the `Dependencies` passes share: the extractor's
context (`cx`), whether the revision has the metadata or manifest (`present`),
the cargo `metadata` document, its `packages` and `dependencies`, and the
`entities`, `relationships` and `limitations` it draws. `add_entity`, `link` and
`entity` add and change items as the built-in draws them. `defaults()` is, in
order:

| Pass       | What it does                                                                                          |
| ---------- | ----------------------------------------------------------------------------------------------------- |
| `metadata` | Imports `inputs.metadataPath`, or runs `cargo metadata` for `inputs.manifestPath` (with trust).       |
| `packages` | Reads the metadata's packages with their stable IDs, what each depends on, and the workspace members. |
| `graph`    | Draws each package and each dependency between two packages it draws.                                 |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Leave packages out or change them before `graph` (a dependency from or to a
package left out isn't drawn); draw what your conventions mean after it. A
revision without the metadata or manifest has no packages, and its extraction is
absent.

## Extending

Cargo's graph says what a workspace builds, not what the team means by it: its
`xtask` crate builds the workspace and isn't part of what it ships, and the
crates from its own registry are its own. These two passes leave `xtask` out,
and mark each crate from the team's registry, published by a `registry:` entity
beside the built-in's `cargo:` ones:

```rust
use projections_extractor_cargo_packages::{PASS_GRAPH, Pass, defaults};
use serde_json::json;

const HOUSE: &str = "sparse+https://crates.acme.example/";

fn shipped() -> Pass {
    Pass::new("shipped", |dependencies| {
        dependencies.packages.retain(|package| package.name != "xtask");
        Ok(())
    })
}

fn house() -> Pass {
    Pass::new("house", |dependencies| {
        let ours: Vec<String> = dependencies
            .packages
            .iter()
            .filter(|package| package.source.strip_prefix("registry+").unwrap_or(&package.source) == HOUSE)
            .map(|package| package.id.clone())
            .collect();
        if !ours.is_empty() {
            dependencies.add_entity("registry:acme", "registry", "acme", json!({"url": HOUSE}));
        }
        for id in ours {
            if let Some(entity) = dependencies.entity(&id) {
                entity["data"]["house"] = json!(true);
            }
            dependencies.link("publishes", "registry:acme", &id);
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_cargo_packages::main(defaults().before(PASS_GRAPH, [shipped()]).after(PASS_GRAPH, [house()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default, and checks that every item
the built-in draws for the packages it keeps is there, unchanged.

## Tests

```sh
cargo test -p projections-extractor-cargo-packages
```

The built-in's output, pinned on its fixtures, is
[`cargo-dependencies`](../cargo-dependencies/README.md#tests)' test.
