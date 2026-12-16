---
description: "The core of nuget-dependencies, public so a team composes its own dependency conventions on top"
---

# NuGet

`projections-extractor-nuget` is the core of the
[`nuget-dependencies`](../nuget-dependencies/README.md) built-in, public so a
team can encode its own dependency conventions on top of it rather than fork it.
The built-in is this crate's default composition:

```rust
projections_extractor_nuget::extract(cx, projections_extractor_nuget::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_nuget::main(defaults().before(PASS_GRAPH, [shipped()]))
}
```

It uses [.NET support](../dotnet-support/README.md) to run the repository's
`dotnet` and the [Rust extractor SDK](../sdk/README.md). Add it from this
repository at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-nuget = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `import(cx)` reads the assets files `inputs.assetsPaths` names, and
  `restore(cx)` restores each project of the revision with the repository's
  `dotnet` into a private folder (with trust), returning the projects it
  `Restored` and the limitations naming those it skipped, with why. Both are
  described in the [built-in's README](../nuget-dependencies/README.md).
- A `Project` is one project's assets: its `path` (what identifies it), the
  `file` its project references are relative to, the `source` its assets came
  from, and the `assets` as NuGet wrote them. `name()` checks they are a
  successful restore's, in assets version 3 or 4, and returns the project's
  name. `targets()` reads each `Target` (`net8.0`, `net8.0/linux-x64`): its
  `alias` and normalized `framework`, the `libraries` it resolves (each
  `Library` with its `name`, resolved `version`, `kind`, `dependencies` and, for
  a project reference, the file it names), and the packages and projects it
  references directly (`direct`, `declared`).
- `project_id(path)`, `target_id(path, target)` and
  `library_id(path, target, name)` write the built-in's IDs. Items an extension
  adds use an ID prefix of its own, never the built-in's (`nuget-project:`,
  `nuget-target:` and `nuget-library:`).

## Passes

A `Pass` is a named step over the `Dependencies` passes share: the extractor's
context (`cx`), whether the assets were `restored`, the `projects`, the
`skipped` projects' limitations, and the extraction's `entities`,
`relationships` and `limitations`. `defaults()` is, in order:

| Pass          | What it does                                                                                                                          |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `assets`      | Imports `inputs.assetsPaths`, or restores each project (with trust) and keeps the limitations naming those it skipped.                |
| `graph`       | Draws each project, its target frameworks, the packages and project references each resolves, their dependencies and the direct ones. |
| `limitations` | `metadata.limitations`: how the assets were read, then each project the restore skipped, with why.                                    |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Leave projects out, or add some, before `graph`; draw what your conventions mean
after it with `add_entity` and `link`, which draw as the built-in does, or
change an entity with `entity(id)`.

## Extending

A team's conventions are passes of their own. Its test projects (`*.Tests`)
aren't part of what it ships, so a pass before `graph` leaves them out. Its own
packages (`Example.Client`, `Example.Core`) come from its internal feed, each
owned by the team its name's next segment names, so a pass after `graph` draws
each team owning each target's resolution of its packages:

```rust
use projections_extractor_nuget::{PACKAGE, PASS_GRAPH, Pass, defaults};
use serde_json::json;

fn shipped() -> Pass {
    Pass::new("shipped", |dependencies| {
        dependencies
            .projects
            .retain(|project| !project.name().is_ok_and(|name| name.ends_with(".Tests")));
        Ok(())
    })
}

fn owners() -> Pass {
    Pass::new("owners", |dependencies| {
        let owned: Vec<(String, String)> = dependencies
            .entities
            .iter()
            .filter(|entity| entity["kind"] == PACKAGE)
            .filter_map(|entity| {
                let team = entity["label"].as_str()?.strip_prefix("Example.")?.split('.').next()?.to_lowercase();
                Some((team, entity["id"].as_str()?.to_owned()))
            })
            .collect();
        for (team, package) in owned {
            let id = format!("team:{team}");
            if dependencies.entities.iter().all(|entity| entity["id"] != id.as_str()) {
                dependencies.add_entity(&id, "team", &team, json!({}));
            }
            dependencies.link("owns", &id, &package);
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_nuget::main(defaults().before(PASS_GRAPH, [shipped()]).after(PASS_GRAPH, [owners()]))
}
```

The definition runs it as a custom extractor, with the built-in's inputs and the
variables its restore needs:

```json
{
  "id": "nuget",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/nuget/Cargo.toml"],
    "sources": ["tools/nuget"]
  },
  "inputs": { "projects": ["src/Web/Web.csproj", "test/Web.Tests/Web.Tests.csproj"] },
  "execution": { "environment": ["HOME", "USERPROFILE", "DOTNET_ROOT", "NUGET_PACKAGES"] },
  "renderer": "dependencies"
}
```

It runs a command, so it requires `--trust` whatever its inputs: every custom
extractor does. That differs from the built-in, which requires trust only to
restore and imports `inputs.assetsPaths` without it.

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these conventions on top of the default over the built-in's
fixture, and checks that every item the built-in draws for the projects it keeps
is there, unchanged.

## Tests

```sh
cargo test -p projections-extractor-nuget
```

The built-in's output on its fixtures is pinned by
[`nuget-dependencies`](../nuget-dependencies/README.md)' tests.
