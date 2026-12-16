---
description: "The core of scip-file-references, public so a team composes its own conventions on top"
---

# SCIP

`projections-extractor-scip` is the core of the
[`scip-file-references`](../scip-file-references/README.md) built-in, public so
a team can encode its own conventions on top of it rather than fork it. The
built-in is this crate's default composition:

```rust
projections_extractor_scip::extract(cx, projections_extractor_scip::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_scip::main(defaults().after(PASS_DOCUMENTS, [generated()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-scip = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `Index`, `Document`, `Occurrence` and `SymbolRole` are the SCIP project's own
  Rust bindings, re-exported so an extension uses the same version.
- `run_indexer(root, files, prefix, definition, cx)` runs the project's indexer
  (`inputs.indexer`, with trust) in the revision, with the checkout's installed
  `node_modules` linked in, and returns the index it wrote: to a private path
  for `{output}` (`OUTPUT`), else to `index.scip` (`DEFAULT_INDEX`), which it
  never overwrites.
- `symbol_key(symbol)` is a symbol's identity without its package version, so a
  version bump alone changes nothing.
- `document_root(bytes, candidates, files, listed)` finds the directory a
  committed index's document paths are relative to.
- `Connection` is the references from one file to the definitions in another:
  each reference's position and symbol, the symbols' keys and up to
  `MAX_EVIDENCE` locations. `file_id(file)` and `reference_id(from, to)` are the
  IDs the built-in draws them with.

The built-in's entity IDs start with `file:`, and its relationship IDs with
`references:`. An item a pass adds uses an ID prefix of its own (`component:`),
so it never collides with the built-in's.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), `inputs.root` (`prefix`), the `index`, where it came from
(`source`) and whether an indexer `generated` it, whether it is `present`, the
`documents` and those `excluded`, the `definitions`, the `connections` and the
`external_references`, and the `entities`, `relationships` and `metadata`.
`defaults()` is, in order:

| Pass          | What it does                                                                                    |
| ------------- | ----------------------------------------------------------------------------------------------- |
| `index`       | Reads `inputs.index`, or runs `inputs.indexer` with trust.                                      |
| `documents`   | Keeps each document of a file the revision has; a committed index naming another file fails.    |
| `definitions` | Finds the files that define each symbol that isn't local.                                       |
| `references`  | Connects each file to the files whose definitions it refers to; counts the external references. |
| `graph`       | Draws each connected file, and its references to each other file.                               |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Leave documents out after `documents`; change the connections after
`references`; annotate or add entities and relationships after `graph`.

## Extending

A team's codegen writes `__generated__/` files, which nobody reviews, and its
files belong to components under `src/`. These passes leave the generated files
out, so their references aren't drawn, and draw each component around its files:

```rust
use projections_extractor_scip::{PASS_DOCUMENTS, PASS_GRAPH, Pass, defaults, file_id};
use projections_extractor_sdk::{key, relationship};
use serde_json::json;
use std::collections::BTreeSet;

/// The team's codegen writes `__generated__/` files, which nobody reviews.
fn generated() -> Pass {
    Pass::new("generated", |database| {
        database.documents.retain(|file, _| !file.contains("/__generated__/"));
        Ok(())
    })
}

/// Each directory under `src/` is a component, drawn around its files.
fn components() -> Pass {
    Pass::new("components", |database| {
        let mut drawn = BTreeSet::new();
        for file in database.connections.keys().flat_map(|(from, to)| [from, to]) {
            let Some((component, _)) = file.strip_prefix("src/").and_then(|rest| rest.split_once('/')) else { continue };
            let id = key(&["component", component]);
            if drawn.insert(component.to_owned()) {
                database.entities.push(json!({"id": id, "kind": "component", "label": component}));
            }
            let edge = relationship("contains", &id, &file_id(file));
            if !database.relationships.contains(&edge) {
                database.relationships.push(edge);
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    let passes = defaults().after(PASS_DOCUMENTS, [generated()]).after(PASS_GRAPH, [components()]);
    projections_extractor_scip::main(passes)
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that the
generated file and its references are gone (references to what it defines now
count as external), that each component contains its files, and that the
extraction is otherwise the built-in's.

## Tests

```sh
cargo test -p projections-extractor-scip
```

The built-in's output, pinned on its fixtures, is
[`scip-file-references`](../scip-file-references/README.md#tests)' test.
