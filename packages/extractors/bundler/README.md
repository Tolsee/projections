---
description: "The core of bundler-dependencies, public so a team composes its own gem conventions on top"
---

# Bundler

`projections-extractor-bundler` is the core of the
[`bundler-dependencies`](../bundler-dependencies/README.md) built-in, public so
a team can encode its own gem conventions on top of it rather than fork it. The
built-in is this crate's default composition:

```rust
projections_extractor_bundler::extract(cx, projections_extractor_bundler::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_bundler::main(defaults().after(PASS_GRAPH, [ownership()]))
}
```

It uses only the [Rust extractor SDK](../sdk/README.md): it reads the revision's
files, with no Ruby, no Bundler and no network. Add it from this repository at
the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-bundler = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `parse_lockfile(text)` reads a `Gemfile.lock` (or `gems.locked`) as
  `Bundler::LockfileParser` does, into a `Lockfile`: its `sources` (`Source`,
  with its `SourceKind`, `remotes` and `options` such as `revision` or `type`),
  every locked gem (`Spec`: name, version, platform, the index of its source,
  the `Requirement`s it depends on, and its line), `dependencies` (what the
  Gemfile declares), `platforms`, `ruby` and `bundler`. Merge conflict markers,
  a gem without a version and a line outside any section fail with the line.
- `parse_gemspec(text)` reads a `*.gemspec` without Ruby, into a `Gemspec`: its
  literal `name`, `version` and `required_ruby_version`, each literal
  `add_dependency`, `add_runtime_dependency` and `add_development_dependency`
  call (`Declared`), and the calls it can't read (`unresolved`).
  `gemspec_beside(cx, lockfile)` is the one gemspec beside a lockfile.
- `lockfile_graph(lockfile, path)` and `gemspec_graph(gemspec, path)` draw a
  `Graph`: the `project-root` project, each gem as `package:<name>`
  (`package_id`), the `depends-on` (or `devDependencies`) relationships, the
  metadata, and which spec each locked gem's entity is drawn from.
  `manifest(path)` is the Gemfile a lockfile locks, and
  `inside(directory, path)` says whether a `PATH` gem is the project's own.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), the `subject` (`Subject::Lockfile` or `Subject::Gemspec`, with
its path), the `lockfile` or `gemspec` read, the `gems` drawn, and the
`entities`, `relationships` and `metadata`. `database.locked(id)` is the `Spec`
and `Source` a locked gem's entity is drawn from. `defaults()` is, in order:

| Pass    | What it does                                                                                                               |
| ------- | -------------------------------------------------------------------------------------------------------------------------- |
| `files` | Chooses the subject: `inputs.lockfile`, the default lockfile, or the gemspec of a gem that tracks none (`inputs.gemspec`). |
| `read`  | Reads the subject's lockfile or gemspec.                                                                                   |
| `graph` | Draws the project, each gem and what depends on what.                                                                      |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change what was read before `graph`; annotate the gems after it. `extract` sorts
the entities and relationships by ID, so a pass may add them in any order. A
revision without a lockfile or a gemspec has no subject, and its extraction is
absent.

The built-in's IDs are `project-root`, `package:<name>` (or
`package:<name>@<version>` for two versions of one name) and
`<kind>:<from>:<to>` for relationships. Items a pass adds use a prefix of their
own (`team:`, say), so they never collide with the built-in's.

## Extending

A team that publishes its own gems on a private gem server, and records which
team owns each one, wants a review to show when a change touches them. The
built-in draws them like any other gem. This pass marks every gem locked from
the team's server as internal, with its owner from a tracked `.gem-owners` file:

```rust
use projections_extractor_bundler::{PASS_GRAPH, Pass, defaults};
use serde_json::json;
use std::collections::BTreeMap;

fn ownership() -> Pass {
    Pass::new("acme-ownership", |database| {
        // Only a lockfile locks gems from a server; a revision without one (before the project) is left as it is.
        if database.lockfile.is_none() {
            return Ok(());
        }
        let owners: BTreeMap<String, String> = database
            .cx
            .read_source(".gem-owners")?
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(gem, team)| (gem.to_owned(), team.trim().to_owned()))
            .collect();
        let mut marks = BTreeMap::new();
        for entity in &database.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            let Some((spec, source)) = database.locked(id) else { continue };
            if source.remotes.iter().any(|remote| remote == "https://gems.acme.test/") {
                marks.insert(id.to_owned(), owners.get(&spec.name).cloned());
            }
        }
        for entity in &mut database.entities {
            let Some(owner) = entity["id"].as_str().and_then(|id| marks.get(id)) else { continue };
            entity["data"]["internal"] = json!(true);
            if let Some(owner) = owner {
                entity["data"]["owner"] = json!(owner);
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_bundler::main(defaults().after(PASS_GRAPH, [ownership()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes this pass on top of the default and checks that the team's
gems carry their owner while every other gem, relationship and the metadata are
the built-in's.

## Tests

```sh
cargo test -p projections-extractor-bundler
```

The built-in's output, pinned on its fixtures, is
[`bundler-dependencies`](../bundler-dependencies/README.md#tests)' test.
