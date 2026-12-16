---
description: "OpenRewrite data tables: Java package usage and build dependencies (graph/v0)"
---

# OpenRewrite data tables — `graph/v0`

Reads the `TypeUses`, `MethodCalls` and `DependenciesInUse` tables that an
OpenRewrite or Moderne run exported as CSV. From them it maps the external
packages (or types) each Java source file uses, inside its build module, and the
artifacts each build project depends on.

Everything comes from the revision's files, read with a small CSV reader. The
only dependencies are the extractor SDK and its library, so there's no JVM,
build, download, third-party code or call to Moderne. See
[the user guide](../../../docs/builtins/extractors/openrewrite-data-tables.md)
for how to produce the tables and configure the projection.

The built-in is composable: it is the default composition of the public
[`openrewrite`](../openrewrite/README.md) library's passes, and this crate only
describes it. The data tables a team's own recipes export, which the built-in
ignores, are passes it adds in a small custom extractor; see
[Extending](#extending).

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `tables` | Directory, or array of directories and `.csv` files, containing the exported tables. Default: the one directory with files named after the tables, or the newest of several timestamped runs. |
| `detail` | `package` (default) or `type`. |
| `packages` | Package prefixes to include. Default: all. |
| `projects` | Map of build project names to module directories. |

## Extending

A team's own recipes export data tables of their own beside OpenRewrite's: one
that finds the feature flags each source file checks, say. The built-in ignores
them. A pass after `uses` reads them, from the CSV files beside the tables, with
the library's CSV reader and draws what they say about the source files the
built-in drew. The extension is a custom extractor: a small Rust program that
runs the library's `main` with the default composition and your passes. It draws
every module, source, package and artifact the built-in draws, under the same
IDs, plus what your passes add:

```rust
use projections_extractor_openrewrite::{PASS_USES, Pass, comments, defaults, parse, project_source, source_id};
use projections_extractor_sdk::{key, relationship};
use serde_json::json;

fn main() -> std::process::ExitCode {
    // The team's `FindFeatureFlags` recipe exports which flags each source file checks.
    let flags = Pass::new("feature-flags", |database| {
        for path in &database.beside {
            let text = database.cx.read_source(path)?;
            if !comments(&text).0.iter().any(|comment| comment == "@name com.example.table.FeatureFlagChecks") {
                continue;
            }
            for row in parse(&text)?.rows {
                let Some(source) = project_source(&database.options, &row[0]) else { continue };
                let source = source_id(&source);
                if database.graph.entities.contains_key(&source) {
                    let id = key(&["flag", &row[1]]);
                    let flag = json!({"id": id, "kind": "feature-flag", "label": row[1]});
                    database.graph.entities.entry(id.clone()).or_insert(flag);
                    database.graph.relate(relationship("checks", &source, &id));
                }
            }
        }
        Ok(())
    });
    projections_extractor_openrewrite::main(defaults().after(PASS_USES, [flags]))
}
```

```json
{
  "id": "openrewrite",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/openrewrite/Cargo.toml"],
    "sources": ["tools/openrewrite"]
  },
  "renderer": "architecture",
  "execution": { "buildOutputs": ["target/rewrite/datatables/**/*.csv"] }
}
```

With `inputs.tables` unset, as here, it reads the newest run Maven's
`rewrite:dryRun` exported to `target/rewrite/datatables/<timestamp>/`, and the
team's tables beside OpenRewrite's there; `execution.buildOutputs` puts those
build outputs in the revision's files (see
[the user guide](../../../docs/builtins/extractors/openrewrite-data-tables.md)).

The [`openrewrite` README](../openrewrite/README.md) describes the core (the CSV
reader, the tables, and the graph's rules), the passes and what each leaves in
the `Database`, and the example its extension conformance test runs.

## Tests

```sh
cargo test -p projections-extractor-openrewrite-data-tables
```

`tests/migration.rs` holds the golden extractions of a JUnit 4 to 5 migration
and the error cases for missing tables and columns; update them with
`PROJECTIONS_UPDATE_GOLDEN=1`. `tests/output.rs` pins the extraction (or
failure) the built-in writes for each fixture and input in
`tests/fixtures/goldens`, byte for byte: both revisions in each detail, found
and declared tables, filters, roots, timestamped runs and malformed tables.
