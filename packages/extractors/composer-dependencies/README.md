---
description: "The packages each composer.json requires and its composer.lock locks, read without PHP (graph/v0)"
---

# Composer dependencies — `graph/v0`

Reads a repository's Composer projects from the revision's files: every
`composer.json` (a monorepo's packages too), the `composer.lock` beside each,
and the path repositories and `replace` entries that link the repository's own
packages to each other. Nothing runs: no PHP, no Composer, no network, so it
needs no `--trust` and reads any history revision. The user guide is
[its page](../../../docs/builtins/extractors/composer-dependencies.md).

The built-in is composable: it is the default composition of the public
[`composer`](../composer/README.md) library's passes, and this crate only
describes it. A team's own package conventions (the layer or owner each
package's `composer.json` records under `extra`, say) are passes it adds in a
small custom extractor; see [Extending](#extending).

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `root` | Repository-relative directory whose `composer.json` files (its own and those below it) are the projects. Default `"."`. |
| `exclude` | Globs, relative to `root`, of `composer.json` files that aren't projects. |

The subject is `<root>/**/composer.json`: a revision with none is
[absent](../../../docs/contracts/extractions.md#presence).

## Reading the files

- Projects (the library's `src/paths.rs`): every `composer.json` under `root`
  but those in a `vendor`, `node_modules`, `fixtures`, `Fixtures`,
  `__fixtures__` or `testdata` directory, under the root manifest's
  `config.vendor-dir`, or matched by `exclude`. One that isn't a JSON object is
  skipped, listed in `metadata.skipped` with why, so one template doesn't hide
  the rest.
- `composer.json` (the library's `src/manifest.rs`): `name` (lowercased, as
  Composer compares names), `type`, `version`, `require`, `require-dev`,
  `replace`, `provide`, and the `url` of each `path` repository (`repositories`
  as a list or an object). Platform packages (`php` and its builds, `hhvm`,
  `ext-*`, `lib-*`, `composer`, `composer-plugin-api`, `composer-runtime-api`)
  are the project's toolchain, not packages.
- `composer.lock` (the library's `src/lockfile.rs`), beside a tracked manifest:
  each entry of `packages` and `packages-dev`, with its version, `require`,
  `replace`, `provide`, source (or dist) URL and reference, and a `path` dist's
  directory.

## Resolution

Each project is resolved with its own lockfile, else with the lockfile of a
project that installs it from a path repository (one with a `path` dist naming
its directory), else none. A required name resolves by the first rule that
applies (`Resolver::resolve` in the library's `src/resolve.rs`):

1. The package the lockfile locks by that name: the project a `path` dist
   installs, else the locked package.
2. A project of that name, when any project's path repository installs from its
   directory, or any project replaces the name. A path repository's `url` is
   matched as PHP's `glob` reads it, segment by segment: `*`, `?`, `[a-z]`,
   `[!c]` and braces (`packages/{billing,support}`, the first 256 expansions).
3. The packages the lockfile locks that replace or provide it at a version the
   requirement accepts (the library's `src/constraint.rs`, Composer's carets,
   tildes, wildcards, hyphen ranges and comparisons; `self.version` is the
   package's own version). An offer that isn't a list of versions (`*`), or a
   constraint it can't read, counts as accepted.
4. A name a project replaces with no project of that name: nothing, which is
   neither drawn nor unresolved.
5. The package by name, with no version.

A project resolved with another project's lockfile has its `require-dev`
resolved by the same rules, but Composer never installs it from there: it gets
no `resolved` version, isn't unresolved, and doesn't reach locked packages.

## Model

<!-- prettier-ignore -->
| Entity | `id` | `kind` | `data` |
|---|---|---|---|
| A project | `project:<directory>` (`project:.` for the root) | `project` | `path`, `name`, `type`, `version`, `lockfile` (the one it is resolved with), `php`; and lists of requirements as Composer prints them (`ext-intl *`): `platform` and `platformDev` (its other platform requirements), `replace` (names replaced that aren't projects) and `provide` |
| A locked package | `package:<name>` (see below) | `package` | `version`, `source`, `reference`, `dev` (locked only in `packages-dev`), `path` (a `path` dist outside the projects) |
| A package no lockfile locks | `package:<name>` | `package` | none |

A project's label is its `name`, else its manifest's path. A package's ID
depends only on its own context, never on how other lockfiles pin it, so an
update in one lockfile is a modified package and never moves another's
(`identity.rs`):

- With one lockfile, a package's name is its identity: Composer locks one
  version of a package per lockfile, so an upgrade, even a major one, is one
  modified package.
- With several, each lockfile's package is named by the directory of the project
  whose lockfile it is (`package:symfony%2Fconsole@apps%2Fadmin`), whether or
  not the others pin it alike.
- A package no lockfile locks for its requirer keeps the bare name, or
  `@unlocked` beside the one lockfile's package of that name.

Relationships, each with ID `<kind>:<from>:<to>` unless noted:

- `depends-on`: a project's `require`, and a locked package's `require`.
  `data.version` is the constraint (also the label), `data.resolved` the version
  locked for it. One that reaches its target by a name the target replaces or
  provides has that name as `data.name` and in its ID
  (`<kind>:<from>:<to>:<name>`), so requiring a package by its own name and by
  one it provides draws both.
- `devDependencies`: a project's `require-dev`, alike.
- `replaces`: a project to each project whose name it replaces, labelled with
  the constraint (`self.version`).
- A locked package no requirement reaches (a lockfile out of date with its
  manifests) is a `depends-on` of its lockfile's project with `data.indirect`.

`metadata` names the `lockfiles` read, the requirements a lockfile should have
locked but didn't (`unresolved`, `[from ID, name]`), `skipped` manifests and
`limitations`. Entities and relationships are sorted by ID.

## Extending

A team's packages follow conventions Composer knows nothing about, usually
recorded in each `composer.json` under `extra`: the architectural layer a
package belongs to, the team that owns it. Add them as a pass of your own after
`graph`, which can read the manifest each project is drawn from
(`database.project(id)`, with the whole manifest as `json`) and the locked
package behind each package (`database.locked(id)`), or before it, to change the
projects or lockfiles read. The extension is a custom extractor: a small Rust
program that runs the library's `main` with the default composition and your
pass. It draws every project, package and relationship the built-in draws, under
the same IDs:

```rust
use projections_extractor_composer::{PASS_GRAPH, Pass, defaults};
use serde_json::json;

fn main() -> std::process::ExitCode {
    // Each project names its owning team in `extra.owner`.
    let owners = Pass::new("owners", |database| {
        let owners: Vec<(String, String)> = database
            .entities
            .iter()
            .filter_map(|entity| entity["id"].as_str())
            .filter_map(|id| Some((id.to_owned(), database.project(id)?.json["extra"]["owner"].as_str()?.to_owned())))
            .collect();
        for (id, owner) in owners {
            if let Some(entity) = database.entities.iter_mut().find(|entity| entity["id"] == id.as_str()) {
                entity["data"]["owner"] = json!(owner);
            }
        }
        Ok(())
    });
    projections_extractor_composer::main(defaults().after(PASS_GRAPH, [owners]))
}
```

```json
{
  "id": "composer",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/composer/Cargo.toml"],
    "sources": ["tools/composer"]
  },
  "renderer": "dependencies"
}
```

The [`composer` README](../composer/README.md) describes the core (the manifest
and lockfile readers, resolution and the graph), the passes, and the complete
example its extension conformance test runs, which checks a monorepo's layering.

## Tests

`tests/fixtures/storefront/v1` and `v2` are a synthetic application whose
`packages/*` path repository installs its own packages, locked together at the
root, a release apart; `framework` is a split monorepo with no lockfile, whose
root replaces the packages under `src/`, beside test fixtures and a committed
`vendor` directory. Manifests and lockfiles are committed as `*.fixture` so
GitHub's dependency graph doesn't read them as this repository's.
`tests/graph.rs` compares `storefront/v2` with `storefront.expected.json`
(`PROJECTIONS_UPDATE_GOLDEN=1` rewrites it) and checks path repositories,
`require` against `require-dev`, platform requirements, provided and replaced
names, a lockfile against none, a stale lockfile, `root` and `exclude`, and a
revision without a `composer.json`.

`tests/output.rs` pins the extraction (or failure) and the diagnostics the
built-in writes for each fixture and input in `tests/fixtures/goldens`, byte for
byte: both storefront revisions and the framework, `root` and `exclude`, a stale
lockfile and provided names, several lockfiles, no lockfile, a `vendor-dir` with
unreadable manifests and shared names, lockfiles Composer can't have written,
and an absent revision.
