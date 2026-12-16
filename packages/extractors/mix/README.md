---
description: "The core of mix-dependencies, public so a team composes its own package conventions on top"
---

# Mix

`projections-extractor-mix` is the core of the
[`mix-dependencies`](../mix-dependencies/README.md) built-in, public so a team
can encode its own package conventions on top of it rather than fork it. The
built-in is this crate's default composition:

```rust
projections_extractor_mix::extract(cx, projections_extractor_mix::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_mix::main(defaults().after(PASS_GRAPH, [ownership()]))
}
```

It uses only the [Rust extractor SDK](../sdk/README.md): it reads the revision's
files, with no Elixir, no Mix and no network. Add it from this repository at the
release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-mix = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `Term` is an Elixir literal as `mix.lock` and `mix.exs` write them: a map,
  tuple, list (keyword lists included), atom, string or number, and any other
  code as an `Expression`, as written. `term.get(key)` is a keyword list's
  value, `term.atom()` and `term.string()` its atom or string.
- `parse_manifest(text)` reads a `mix.exs` as data, without running it, into a
  `Manifest`: its `app`, `version`, an umbrella's `apps_path`, the `Dependency`s
  its `deps` list declares (`None` when code builds the list), and the whole
  keyword list `project/0` returns, as `project`, for what a team records there.
  `dependency(term)` reads one dependency tuple.
- `parse_lockfile(text)` reads `mix.lock` into `Locked` packages: each one's
  SCM, Hex package, version, source (`hexpm`, `hexpm:<organization>`, a Git
  URL), Git commit and options, managers, dependencies and line.
- `graph(projects, lockfile, path)` draws a `Graph` of `Project`s (the root
  first) and the lockfile: each project's declared dependencies, each locked
  package's own, and the locked packages nothing declared reaches (stale or
  unreferenced), with the metadata and which lock entry each package's entity is
  drawn from. `local(directory, path)` is where a path dependency points.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), whether the revision is `present`, the `root`, the `projects`
(each with its `definition`, the `project/0` keyword list), the `lock_path` and
`lockfile`, the `packages` drawn, and the `entities`, `relationships` and
`metadata`. `database.project(id)` is the `Project` an entity is drawn from, and
`database.locked(id)` the `Locked` package behind a package's entity.
`defaults()` is, in order:

| Pass       | What it does                                                                          |
| ---------- | ------------------------------------------------------------------------------------- |
| `projects` | Reads the root's `mix.exs` in `inputs.root` and, for an umbrella, each application's. |
| `lockfile` | Reads `mix.lock` beside the root's `mix.exs`.                                         |
| `graph`    | Draws the projects, the packages and what depends on what, with the metadata.         |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change what was read before `graph`; annotate what it drew after it. `extract`
sorts the entities and relationships by ID, so a pass may add them in any order.
A revision without the project isn't `present`, and its extraction is absent.

The built-in's IDs are `project-root`, `project:<app>` for an umbrella
application, `package:<name>` and `depends-on:<from>:<to>`. Items a pass adds
use a prefix of their own (`team:`, say), so they never collide with the
built-in's.

## Extending

An umbrella's applications record their owning team in `mix.exs`'s `project/0`,
as `acme: [owner: "payments"]`, and the company publishes its own packages in
its Hex organization. The built-in draws neither. This pass draws each
application's owner and marks the organization's packages as internal:

```rust
use projections_extractor_mix::{PASS_GRAPH, Pass, Term, defaults};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn ownership() -> Pass {
    Pass::new("acme-ownership", |database| {
        let mut marks: BTreeMap<String, Value> = BTreeMap::new();
        for entity in &database.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            let owner = database
                .project(id)
                .and_then(|project| project.definition.as_ref())
                .and_then(|definition| definition.get("acme"))
                .and_then(|acme| acme.get("owner"))
                .and_then(Term::string);
            if let Some(owner) = owner {
                marks.insert(id.to_owned(), json!({"owner": owner}));
            } else if database.locked(id).is_some_and(|package| package.source.as_deref() == Some("hexpm:acme")) {
                marks.insert(id.to_owned(), json!({"internal": true}));
            }
        }
        for entity in &mut database.entities {
            let Some(Value::Object(mark)) = entity["id"].as_str().and_then(|id| marks.get(id)) else { continue };
            for (field, value) in mark {
                entity["data"][field] = value.clone();
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_mix::main(defaults().after(PASS_GRAPH, [ownership()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes this pass on top of the default and checks that the
applications carry their owners and the organization's package is internal,
while every other package, every relationship and the metadata are the
built-in's.

## Tests

```sh
cargo test -p projections-extractor-mix
```

The built-in's output, pinned on its fixtures, is
[`mix-dependencies`](../mix-dependencies/README.md#tests)' test.
