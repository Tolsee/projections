---
description: The resolved Cargo package graph (graph/v0)
---

# Cargo dependencies — `graph/v0`

The resolved package graph, direct and transitive, presented by the graph
renderer's
[`dependencies` view](../../renderers/graph/README.md#dependency-graphs).

- `metadataPath`: optional, existing JSON from
  `cargo metadata --format-version 1`. This is the read-only mode.
- Otherwise `cargoPath` defaults to `cargo`, and `manifestPath` defaults to
  `Cargo.toml`. The extractor executes
  `cargo metadata --format-version 1 --manifest-path <validated manifest>`.

Requires metadata version 1 with a populated `resolve` graph; `--no-deps`
metadata is rejected. Nodes identify resolved packages by name, source
(registry, Git repository without its requested revision or resolved commit, or
`local`) and the semver-compatible line Cargo unifies versions within (`@1`,
`@0.4`), never by full version or Cargo's absolute path IDs. A compatible update
is one modified package, and an ID never depends on which other versions the
graph holds; a new major line is another package, as it is to Cargo. Two
versions of one line resolved at once (from two Git revisions) are told apart by
their full version. The version and full source are package data. Workspace
membership and dependency aliases, kinds, and target conditions are preserved.
This is Cargo's resolved graph, not a single-target build graph. Local (path)
packages are identified by name, and those that share a name by their
workspace-relative directory (`cargo:util:local@crates%2Fa%2Futil`), never
merged.

The extraction is a function of the revision, whether it is extracted in place
or in a workspace: Cargo reads the workspace's `Cargo.lock` only when the
revision holds it, never one Git ignores (a developer's, or one an earlier
extraction left in a reused workspace). With Cargo 1.97 or later it resolves
against a scratch copy, so the checkout is never written; without a lockfile, or
with one that doesn't match the manifests, the versions Cargo had to choose
follow the registry at extraction time, and the extraction says so. An older
Cargo reads and may update the workspace's own lockfile, and in place it can't
ignore one Git ignores: that extraction is marked approximate.

Shared input, path and trust rules for native ecosystem extractors are in
[the extractors overview](../README.md#ecosystem-extractors).

## Extending

The built-in is composable: it is the default composition of the
[`cargo-packages`](../cargo-packages/README.md) library's passes, `metadata`,
`packages` and `graph`. A team's conventions Cargo doesn't know about (crates it
doesn't ship, a registry of its own, which team owns a crate) are passes of its
own before or after one of them. The extension is a custom extractor: a small
Rust program that runs the library's `main` with the default composition and
your passes. It draws every other item the built-in draws, under the same IDs:

```rust
use projections_extractor_cargo_packages::{PASS_GRAPH, Pass, defaults};

fn main() -> std::process::ExitCode {
    // The workspace's `xtask` crate builds it; it isn't part of what it ships.
    let shipped = Pass::new("shipped", |dependencies| {
        dependencies.packages.retain(|package| package.name != "xtask");
        Ok(())
    });
    projections_extractor_cargo_packages::main(defaults().before(PASS_GRAPH, [shipped]))
}
```

```json
{
  "id": "deps",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/deps/Cargo.toml"],
    "sources": ["tools/deps"]
  },
  "inputs": { "metadataPath": "target/cargo-metadata.json" },
  "renderer": "dependencies"
}
```

It runs a command, so it requires `--trust` whatever its inputs, as every custom
extractor does. The [`cargo-packages` README](../cargo-packages/README.md)
describes the core (`resolve`, `model`, the IDs), the passes, and the example
its extension conformance test runs.

## Tests

`tests/output.rs` pins the extraction (or failure) the built-in writes for each
fixture and input in `tests/fixtures/goldens`, byte for byte: imported metadata,
Cargo run with a stand-in against each lockfile state, and the metadata it
refuses. Regenerate them with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-cargo-dependencies --test output`.
