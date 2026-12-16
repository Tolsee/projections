---
description: "The core of openrewrite-data-tables, public so a team composes its own conventions on top"
---

# OpenRewrite

`projections-extractor-openrewrite` is the core of the
[`openrewrite-data-tables`](../openrewrite-data-tables/README.md) built-in,
public so a team can encode its own conventions on top of it rather than fork
it. The built-in is this crate's default composition:

```rust
projections_extractor_openrewrite::extract(cx, projections_extractor_openrewrite::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_openrewrite::main(defaults().after(PASS_USES, [flags()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-openrewrite = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `parse(text)` reads a CSV file as OpenRewrite exports it (RFC 4180, CRLF or
  LF) into a `Csv` of its `header` and `rows`; `comments(text)` reads the
  `# @name …` lines above the header, which identify a data table without
  parsing it.
- `Table` is a data table the built-in knows (`TypeUses`, `MethodCalls` and
  `DependenciesInUse`), with its columns; `read(path, text)` reads one into a
  `Read` of its rows (`None` for any other table) and `identify` says which it
  is.
- `table_paths(cx, inputs, options)` finds the tables: those `inputs.tables`
  names, or the one directory that holds them, or the newest of several
  timestamped runs (`newest_run`), failing when the runs are one per module
  (`one_run_per_build`). `options(inputs)` and `source_root(cx, inputs)` read
  the drawing `Options`.
- `uses(graph, tables, options)` and `dependencies(graph, tables, options)` draw
  the tables into a `Graph` of entities and relationships by ID, the
  unattributed types, the unplaced projects and every source row's build module.
  `build` runs both. `project_source`, `module_of`, `source_set`, `package_of`,
  `simple_name`, `type_name` and `kept` are the rules they draw with;
  `source_id(source)` is a source file's entity ID, `Graph::module` adds a
  module and `Graph::relate` a relationship.

The built-in's entity IDs start with `module:`, `source:`, `package:`, `type:`,
`project:` and `artifact:`, and its relationship IDs with their kind
(`contains:`, `uses:`, `depends-on:`). An item a pass adds uses an ID prefix of
its own (`flag:`), so it never collides with the built-in's.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), the drawing `options`, whether the tables are `present`, the
`tables` read, the CSV files `ignored` and every other CSV file `beside` them,
the `graph`, and more `metadata`. `defaults()` is, in order:

| Pass           | What it does                                                                                          |
| -------------- | ----------------------------------------------------------------------------------------------------- |
| `tables`       | Finds the tables and reads the ones the built-in knows; the other CSV files beside them are `beside`. |
| `uses`         | Draws each source file's uses of packages (or types), inside its build module.                        |
| `dependencies` | Draws each build project's dependencies, inside the module `inputs.projects` or its name places it.   |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change `options` before `uses`; read the tables `beside` them, or annotate the
source files and packages, after `uses`.

## Extending

A team's own recipe exports a data table of its own: which feature flags each
source file checks. This pass reads it from the CSV files beside the tables and
draws each flag a drawn source file checks:

```rust
use projections_extractor_openrewrite::{PASS_USES, Pass, comments, defaults, parse, project_source, source_id};
use projections_extractor_sdk::{key, relationship};
use serde_json::json;

/// The team's `FindFeatureFlags` recipe exports which flags each source file checks.
fn flags() -> Pass {
    Pass::new("feature-flags", |database| {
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
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_openrewrite::main(defaults().after(PASS_USES, [flags()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes this convention (reading the columns by name) on top of the
default and checks that the flag a drawn source checks is drawn once, that a
source the built-in didn't draw adds nothing, and that the extraction is
otherwise the built-in's.

## Tests

```sh
cargo test -p projections-extractor-openrewrite
```

The built-in's output, pinned on its fixtures, is
[`openrewrite-data-tables`](../openrewrite-data-tables/README.md#tests)' test.
