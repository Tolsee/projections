---
description: "The gems a Gemfile.lock locks, read without Ruby (graph/v0)"
---

# Bundler dependencies — `graph/v0`

Reads a Bundler project's `Gemfile.lock` (or `gems.locked`) from the revision's
files: the gems it locks from each source, what each gem depends on, and the
gems the Gemfile declares. A gem that tracks no lockfile is read from its
`*.gemspec` instead ([below](#reading-a-gemspec)). Nothing runs: no Ruby, no
Bundler, no network, so it needs no `--trust` and reads any history revision.
The user guide is
[its page](../../../docs/builtins/extractors/bundler-dependencies.md).

The built-in is composable: it is the default composition of the public
[`bundler`](../bundler/README.md) library's passes, and this crate only
describes it. A team's own gem conventions (its private gem server, who owns
each gem) are passes it adds in a small custom extractor; see
[Extending](#extending).

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `lockfile` | Repository-relative lockfile. Default `Gemfile.lock`, or `gems.locked` when only it exists, beside the `gemspec` when one is named. Any `*.gemfile.lock` (an Appraisal gemfile's, say) works too. |
| `gemspec` | Repository-relative `*.gemspec`, read when the lockfile isn't tracked. Default the one `*.gemspec` beside the lockfile; with several there, name one. |

The lockfile is the subject, or the gemspec when the lockfile isn't tracked: a
revision without either is
[absent](../../../docs/contracts/extractions.md#presence).

## Reading the lockfile

The library's `src/lockfile.rs` reads the sections Bundler writes, as
`Bundler::LockfileParser` does:

- `GEM`, `GIT`, `PATH` and `PLUGIN SOURCE`: each source's `remote:` lines and
  options (`revision`, `branch`, `tag`, `ref`, `glob`), and under `specs:` each
  locked gem, `name (version)` or `name (version-platform)`, with the gems it
  depends on and their requirements (`actionpack (= 7.1.4)`). The version runs
  to the first `-`, as in Bundler.
- `DEPENDENCIES`: what the Gemfile declares, with its requirements; the `!` a
  gem from a source of its own carries is dropped.
- `PLATFORMS`, `RUBY VERSION` and `BUNDLED WITH`. `CHECKSUMS` and any section a
  newer Bundler adds are skipped; merge conflict markers are an error.

## Reading a gemspec

The library's `src/gemspec.rs` reads a gemspec line by line, without Ruby, as
`mix-dependencies` reads `mix.exs`: each `add_dependency`,
`add_runtime_dependency` and `add_development_dependency` call whose arguments
are string literals (`"…"`, `'…'`, `%q<…>`, with or without parentheses or
`.freeze`) or arrays of them, and the `name`, `version` and
`required_ruby_version` assignments (a string, an array or
`Gem::Requirement.new(…)` of them). Several requirements are joined with `, `,
as Bundler writes them. A dependency call with any other argument (a constant,
interpolation) is listed in `metadata.unresolved` as `<file>:<line>: <call>`; a
`version` naming a constant (`Sidekiq::VERSION`) is usual and left out.

The gemspec is the `project-root` project, labelled with its file name, with
`path`, `gemspec`, and `name`, `version` and `ruby` when literal. Each declared
gem is `package:<name>` with empty `data`; its relationship from the project is
`depends-on`, or `devDependencies` for a development dependency, with the
requirement as `data.version` and the label. Evidence names the gemspec line.

## Model

<!-- prettier-ignore -->
| Entity | `id` | `kind` | `data` |
|---|---|---|---|
| The project | `project-root` | `project` | `path` (the lockfile's directory), `platforms`, `ruby`, `bundler` |
| A locked gem | `package:<name>` | `package` | `version`; `source` (the gem server's URL, `git+<url>`, or the `PATH` directory); `revision`, `branch`, `tag`, `ref` and `glob` for Git; `workspaceMember` for a `PATH` gem inside the repository; `plugin` for a plugin source |
| A declared gem no platform locks | `package:<name>` | `package` | none |

The project's label is the Gemfile the lockfile locks (`Gemfile`, `gems.rb`).
Bundler locks one version of each gem, so a gem's name is its identity: an
upgrade, even across a major version, is one modified package, and its version
is data. The specs that lock one gem for several platforms
(`nokogiri (1.16.7-x86_64-linux)`, `nokogiri (1.16.7-arm64-darwin)`) are one
package with the dependencies of all of them; the platforms are only the
project's `platforms`. Two versions of one name, which Bundler never writes, are
told apart as `package:<name>@<version>`.

Relationships are `depends-on` (ID `depends-on:<from>:<to>`): from the project
to each gem `DEPENDENCIES` declares, and from each gem to each it depends on,
with the requirement as `data.version` and the label. A gem nothing declared
reaches (a hand-edited or stale lockfile) is kept, with a relationship from the
project marked `data.indirect`, which the `dependencies` renderer folds into the
project's summary rather than counting as direct. `metadata` names the
`lockfile`, the dependencies no spec locks (`unresolved`, `[from ID, name]`;
Bundler itself, which no lockfile locks, is left out) and `limitations`.
Entities and relationships are sorted by ID; evidence names the lockfile line.

## Extending

A team's gems follow conventions Bundler knows nothing about: the private gem
server it publishes its own gems on, which team owns each one, the gems it
allows. Add them as a pass of your own after `graph`, which can read the spec
and source each gem is drawn from (`database.locked(id)`), or before it, to
change what was read. The extension is a custom extractor: a small Rust program
that runs the library's `main` with the default composition and your pass. It
draws every gem and relationship the built-in draws, under the same IDs:

```rust
use projections_extractor_bundler::{PASS_GRAPH, Pass, defaults};
use serde_json::json;

fn main() -> std::process::ExitCode {
    let internal = Pass::new("internal-gems", |database| {
        // Gems locked from the company's own gem server are its own.
        let internal: Vec<String> = database
            .entities
            .iter()
            .filter_map(|entity| entity["id"].as_str())
            .filter(|id| database.locked(id).is_some_and(|(_, source)| source.remotes.iter().any(|remote| remote.contains("gems.example.com"))))
            .map(str::to_owned)
            .collect();
        for entity in &mut database.entities {
            if entity["id"].as_str().is_some_and(|id| internal.iter().any(|known| known == id)) {
                entity["data"]["internal"] = json!(true);
            }
        }
        Ok(())
    });
    projections_extractor_bundler::main(defaults().after(PASS_GRAPH, [internal]))
}
```

```json
{
  "id": "gems",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/gems/Cargo.toml"],
    "sources": ["tools/gems"]
  },
  "renderer": "dependencies"
}
```

The [`bundler` README](../bundler/README.md) describes the core (the lockfile
and gemspec readers and the graph), the passes, and the complete example its
extension conformance test runs, which also names each gem's owner.

## Tests

`tests/fixtures/rails-app/v1` and `v2` are one Rails application's lockfile a
release apart, each read by Bundler's own `Bundler::LockfileParser`. They are
committed as `Gemfile.lock.fixture` so GitHub's dependency graph doesn't read
their old pins as this repository's dependencies; the tests copy them in as
`Gemfile.lock`. `tests/lockfile.rs` compares `v2` with `rails-app.expected.json`
(`PROJECTIONS_UPDATE_GOLDEN=1` rewrites it), checks direct and transitive
dependencies, Git and path sources, an upgrade across the two revisions, a gem
library's `gems.locked`, and a revision without the lockfile. A gem without a
lockfile is read from its gemspec (literal and computed declarations,
development dependencies, a lockfile taking over once tracked), a named gemspec
reads its own directory, and several beside the lockfile need a name; the
library's `src/gemspec.rs` tests every literal form it reads.

`tests/output.rs` pins the extraction (or failure) the built-in writes for each
fixture and input in `tests/fixtures/goldens`, byte for byte: both Rails
revisions, a gem library's `gems.locked`, every kind of source and option, an
Appraisal gemfile's lockfile, absent revisions, lockfiles Bundler can't have
written, and gemspecs.
