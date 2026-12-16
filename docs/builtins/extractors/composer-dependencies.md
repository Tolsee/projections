# Composer dependencies

This extractor maps a PHP repository's Composer dependencies: every
`composer.json` in it is a project, with what it requires and the versions its
`composer.lock` locks, and every package those pull in. A monorepo's own
packages, installed from a path repository or replaced by its root, are linked
to each other. Compared across a pull request, it shows which packages were
added, removed, upgraded or downgraded, and what pulls them in.

<!-- generated: facts -->

- ID: `composer-dependencies`
- Extraction schema: [`graph/v0`](../../reference/schemas/graph.md)
- Drawn by default with: [`dependencies`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `composer.json`, `**/composer.json`

<!-- end generated: facts -->

## When to use it

Use it in a Laravel or Symfony application, a PHP library, or a monorepo of
Composer packages, to review dependency changes as a graph rather than a
lockfile diff: a `composer update` that moves a framework and its components, a
new package and everything it brings, a new package of the monorepo's own, or
the PHP version and extensions a project requires.

It reads `composer.json` and `composer.lock` as data, so it runs on any pull
request without `--trust`, needs no PHP, no Composer and no network, and reads
any revision in history.

It covers Composer only. For Node use
[`workspace-dependencies`](workspace-dependencies.md), for Rust
[`cargo-dependencies`](cargo-dependencies.md), for Python
[`python-dependencies`](python-dependencies.md), for Ruby
[`bundler-dependencies`](bundler-dependencies.md), for Elixir
[`mix-dependencies`](mix-dependencies.md), for Go
[`go-dependencies`](go-dependencies.md), and for .NET
[`nuget-dependencies`](nuget-dependencies.md).

## What it reads

- Every `composer.json` under `root`, except those in `vendor`, `node_modules`
  and test fixture directories (`fixtures`, `Fixtures`, `__fixtures__`,
  `testdata`), in the root's `config.vendor-dir`, or matched by `exclude`. Each
  is a `project` card named by its `name`, with its `type`, its `version` when
  it writes one, the `php` version it requires and its other platform
  requirements (`ext-*`, `lib-*`, `composer-plugin-api`) as `platform`, and
  those of `require-dev` as `platformDev`, each a list as Composer prints them
  (`ext-intl *`). Platform requirements are the PHP that runs the project, not
  packages, so they are never cards.
- The `composer.lock` beside a project: each package in `packages` and
  `packages-dev` with its `version`, its source and the commit it pins
  (`reference`), and what it requires in turn. A package only `require-dev`
  needs is marked `dev`. A project that a path repository installs and that
  tracks no lockfile of its own is resolved with the lockfile of the project
  that installs it.

Each `require` is a dependency and each `require-dev` a dev dependency, labelled
with its constraint (`^7.9`) and carrying the version it resolved to. A name
resolves, in order, to the package its lockfile locks by that name (a path
repository's package is the project itself), a project of the repository
(below), the locked packages that replace or provide it
(`psr/log-implementation`) at a version the constraint accepts, or, without a
lockfile, the package with no version: a project that tracks no lockfile shows
its constraints.

A required name is the repository's own project when a path repository
(`{"type": "path", "url": "packages/*"}`) installs from a project of that name,
or when a project replaces it. A split monorepo's root, which replaces each
package it splits out (`"illuminate/support": "self.version"`), is drawn with a
`replaces` relationship to each, and its packages' requirements on each other
point at their cards. A name a project replaces with no project of that name
(Symfony's polyfill trick, `"symfony/polyfill-php80": "*"`) is installed by
nothing, so it isn't drawn; the project's card lists it under `replace`.

Composer locks one version of a package per lockfile, so a package's name is its
identity and an upgrade, even a major one, is one modified package. In a
repository with several lockfiles, each lockfile's packages are its own cards,
named by its project's directory, so updating one lockfile never moves
another's.

## Options

<!-- generated: inputs -->
<!-- prettier-ignore -->
| Input | Meaning |
|---|---|
| `exclude` | Globs, relative to root, of composer.json files that aren't projects, besides those under vendor, node_modules and test fixture directories. |
| `root` | Repository-relative directory whose composer.json files (its own and those below it) are the projects; default ".". |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`composer`](../../../packages/extractors/composer/README.md) library. When your
packages follow conventions Composer knows nothing about, usually recorded in
each `composer.json` under `extra` (the layer a package belongs to, the team
that owns it), add them as a pass after the graph is drawn: it can read each
project's whole manifest and the locked package behind each package. To check a
monorepo's layering, mark the requirements that reach up a layer. You write this
in a small typed program, run as a custom extractor, without forking the
built-in; it keeps every project, package and relationship the built-in draws,
under the same IDs. See
[Extending](../../../packages/extractors/composer-dependencies/README.md#extending).

## What a comparison shows

- **Added or removed packages**: a new dependency with everything it pulls in,
  or a package no longer locked.
- **Upgrades and downgrades** as modified packages, which the
  [`dependencies`](../renderers/graph.md) renderer labels by the part of the
  version that moved and tallies in its summary bar, with how many direct
  dependencies changed. A branch version (`dev-main`) that moves to another
  commit changes its `reference`.
- **Constraint changes**, such as `^3.5` becoming `^3.8`.
- **New or removed projects** of a monorepo, and the requirements between them.
- **The PHP version and extensions a project requires**, as a modified project.

`projections explore --sweep` counts a Dependabot-style bump (constraints,
versions and commits moving, transitive packages coming and going) as only
moving versions; a direct dependency's major upgrade is a real change.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "composer-dependencies",
  "id": "composer-dependencies",
  "presentation": {
    "versionAttributes": [
      "version",
      "resolved",
      "reference",
      "php",
      "platform",
      "platformDev"
    ]
  },
  "renderer": "dependencies",
  "title": "Composer dependencies"
}
```

<!-- end generated: definition -->

`projections explore` proposes it wherever the repository has a `composer.json`.

## Limitations

- Composer reads repositories from the root package only; any project's path
  repositories count here, since a monorepo's packages are installed from
  whichever manifest declares them.
- A path package's `require-dev` is never installed from the lockfile of the
  project that installs it, so it is drawn to the package that lockfile locks by
  that name without the version, or to an unversioned package.
- A project without a lockfile shows what it requires, not what Composer would
  install: there's no resolution, so its packages have no versions and nothing
  of their own.
- Repositories other than path ones (VCS, Satis, private Packagist) aren't read;
  a locked package from one shows its source URL.
- Because it reads the files rather than querying Packagist, it doesn't include
  vulnerability data, licenses or package contents.

## Related

- [`graph`](../renderers/graph.md): draws this graph with its `dependencies`
  presentation.
- [`workspace-dependencies`](workspace-dependencies.md),
  [`cargo-dependencies`](cargo-dependencies.md),
  [`nuget-dependencies`](nuget-dependencies.md),
  [`python-dependencies`](python-dependencies.md),
  [`bundler-dependencies`](bundler-dependencies.md),
  [`go-dependencies`](go-dependencies.md) and
  [`mix-dependencies`](mix-dependencies.md): the same dependency graph for other
  ecosystems.

## How it works

See the
[package README](../../../packages/extractors/composer-dependencies/README.md)
for the reading rules and the extraction model.

## Build your own

To add your conventions to this graph, extend the built-in (see
[above](#extending-it-with-your-conventions)). Consider a custom extractor of
your own when you need what the files don't say: what Composer would resolve for
a project without a lockfile, the packages a private repository serves, or which
classes a package autoloads. Running `composer show --tree` in an extractor that
declares `--trust` gives Composer's own view. To draw the same graph
differently, keep this extractor and write a custom renderer.

[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and
[Extraction schema](../../guides/schemas.md#extraction-schema) documents the
output format.
