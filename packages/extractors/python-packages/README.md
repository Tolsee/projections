---
description: "The core of python-dependencies, public so a team composes its own package conventions on top"
---

# Python packages

`projections-extractor-python-packages` is the core of the
[`python-dependencies`](../python-dependencies/README.md) built-in, public so a
team can encode its own package conventions on top of it rather than fork it.
The built-in is this crate's default composition:

```rust
projections_extractor_python_packages::extract(cx, projections_extractor_python_packages::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_python_packages::main(defaults().after(PASS_GRAPH, [ownership()]))
}
```

It uses only the [Rust extractor SDK](../sdk/README.md) and `toml`: it reads the
revision's files, with no Python and nothing installed. Add it from this
repository at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-python-packages = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `Manifest` is a `pyproject.toml` (its path and whole `document`): its name,
  version, `requires-python`, build system, uv workspace and `declarations` (PEP
  621 `[project]`, PEP 735 `[dependency-groups]`, Poetry's, PDM's and uv's
  development dependencies), each a `Declaration` of a `Dependency`.
  `project(manifest, directory)` reads one into a `Project`, and
  `projects(cx, files, base, manifest)` the root and a uv workspace's members.
- `parse_uv`, `parse_poetry`, `parse_pdm` and `parse_requirements` read a
  lockfile, or pinned requirements files, into one `Lockfile` shape: its
  `Locked` packages (name, version, source, dependencies and each extra's), what
  it records each project declaring, and the requirement lines it skipped.
  `apply(projects, lockfile)` puts what the lockfile records into the projects.
- `Manager` and `manager(definition, manifest, lockfiles, requirements)` choose
  whose files are read; `requirement_files` finds the requirements files.
- `graph(projects, lockfile)` draws a `Graph`: each project, the locked packages
  they reach (following a package's extras only where something requests them),
  stable identities that leave versions out, the relationships, what no locked
  package resolves, and which project or locked package each entity is drawn
  from. `normalize(name)` is a package name as PEP 503 compares it.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), whether the revision is `present`, the `base`, the root
`manifest`, the `manager`, the `requirement_files`, the `projects` (each with
its whole `pyproject.toml` as `document`), the `lockfile`, the `project_ids` and
`packages` drawn, and the `entities`, `relationships` and `metadata`.
`database.project(id)` is the `Project` an entity is drawn from, and
`database.locked(id)` the `Locked` package behind a package's entity.
`defaults()` is, in order:

| Pass       | What it does                                                                                                 |
| ---------- | ------------------------------------------------------------------------------------------------------------ |
| `projects` | Reads the root's `pyproject.toml` and a uv workspace's members, and chooses the manager.                     |
| `lockfile` | Reads the manager's lockfile, or the requirements files, and applies what it records the projects declaring. |
| `graph`    | Draws the projects, the packages and what depends on what, with the metadata.                                |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change what was read before `graph`; annotate what it drew after it. `extract`
sorts the entities and relationships by ID, so a pass may add them in any order.
A revision without the project isn't `present`, and its extraction is absent.

The built-in's IDs are `project:<name>` (`project-root` for an unnamed root,
`project:./<directory>` for an unnamed member), `package:<name>` (with `@<line>`
or `@<version>` for the other copies of a name locked at several versions) and
`dependency:<parts>` for relationships. Items a pass adds use a prefix of their
own (`team:`, say), so they never collide with the built-in's.

## Extending

A uv workspace's members record their owning team in a `[tool.acme]` table of
their `pyproject.toml`, and the company serves its own packages from a private
index. The built-in draws neither. This pass draws each member's owner and marks
the index's packages as internal:

```rust
use projections_extractor_python_packages::{PASS_GRAPH, Pass, defaults};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn ownership() -> Pass {
    Pass::new("acme-ownership", |database| {
        let mut marks: BTreeMap<String, Value> = BTreeMap::new();
        for entity in &database.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            let owner = database
                .project(id)
                .and_then(|project| project.document.as_ref())
                .and_then(|document| document["tool"]["acme"]["team"].as_str());
            if let Some(owner) = owner {
                marks.insert(id.to_owned(), json!({"owner": owner}));
            } else if database
                .locked(id)
                .is_some_and(|package| package.source.as_deref() == Some("https://pypi.acme.test/simple"))
            {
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
    projections_extractor_python_packages::main(defaults().after(PASS_GRAPH, [ownership()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes this pass on top of the default and checks that the members
carry their owners and the private index's package is internal, while every
other package, every relationship and the metadata are the built-in's.

## Tests

```sh
cargo test -p projections-extractor-python-packages
```

The built-in's output, pinned on its fixtures, is
[`python-dependencies`](../python-dependencies/README.md#tests)' test.
