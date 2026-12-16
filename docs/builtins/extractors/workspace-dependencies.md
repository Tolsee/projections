# Workspace dependencies

This extractor maps the packages in a Node workspace (npm, pnpm, Yarn or Bun)
and the full transitive dependency tree behind them: what each workspace package
declares, what the lockfile resolves it to, and what those packages pull in.
Compared across a pull request, it shows which dependencies were added, removed,
upgraded, or downgraded—and what pulls them in.

<!-- generated: facts -->

- ID: `workspace-dependencies`
- Extraction schema: [`graph/v0`](../../reference/schemas/graph.md)
- Drawn by default with: [`dependencies`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `package.json`

<!-- end generated: facts -->

## When to use it

Use this extractor in any repository with a root `package.json`—single-package
or monorepo—when you want to review dependency changes as a graph instead of
wading through a lockfile diff. A new direct dependency and the dozens of
transitive packages it brings, a major bump deep in the tree, or two versions of
the same package installed side by side all stand out immediately.

Because it only reads manifests and lockfiles, it runs safely on any pull
request without `--trust`, and it is the default projection the CLI shows for
repositories with a root `package.json` and no definitions yet.

It covers JavaScript and TypeScript packages only. For Rust use
[`cargo-dependencies`](cargo-dependencies.md), and for .NET use
[`nuget-dependencies`](nuget-dependencies.md).

## What it reads

- The root `package.json` (required) along with every workspace package it
  selects via npm, Yarn or Bun `workspaces` or pnpm's `pnpm-workspace.yaml`.
- The lockfile: `package-lock.json` or `npm-shrinkwrap.json` (npm 7+),
  `pnpm-lock.yaml` (lockfile versions 5 through 9), `yarn.lock` (Yarn Classic or
  Berry), or `bun.lock` (Bun 1.2+, lockfile versions 0 through 3). Bun's older
  binary `bun.lockb` isn't read: the graph then shows declared ranges without
  resolved versions, and its metadata says to run
  `bun install --save-text-lockfile` once to write `bun.lock`. A lockfile
  version newer than these fails with a message naming it, and
  `projections doctor` and `projections explore` report it before the extractor
  runs.

The package manager is chosen from `inputs.packageManager`, then
`package.json`'s `packageManager` field, and finally whichever lockfile is
present. Nothing gets installed or executed: the lockfile is parsed using each
manager's own resolution rules, matching what `npm ci`,
`pnpm install --frozen-lockfile`, `yarn install --immutable` or
`bun install --frozen-lockfile` would install.

Each workspace package becomes a `package` entity, and each installed
third-party package becomes an `external-package` with its `version` and where
it was fetched from: its `source` (`registry`, `git`, `tarball`, `file` or
`link`, and the registry or Git host, as scheme and host only, never a path or
credentials) and a fingerprint of its `integrity` hash, never the hash itself.
For pnpm, Yarn Berry and Bun, whose lockfiles don't record a registry package's
URL, the registry comes from the repository's `.npmrc`, `pnpm-workspace.yaml`,
`.yarnrc.yml` or `bunfig.toml`, and npm fetches a `registry.npmjs.org` URL from
the registry `.npmrc` configures, as its `replace-registry-host` says. Both
record the package's `name`, which an ID may encode (a second installed version
is `package:<name>@<line>`), so selecting by name covers every version. Declared
dependencies (`dependencies`, `devDependencies`, `peerDependencies`, and
`optionalDependencies`) become typed edges recording both the declared range and
the resolved version. Because entity IDs exclude versions, an upgrade appears as
a single modified package rather than a removal and an addition. A dependency
installed under an alias (`"web-vitals-soft-navs": "npm:web-vitals@6.2.1"`, or a
pnpm or Bun `workspace:<name>@<range>`) points at the package it installs and
records its key as `alias`, which the package's card shows:
`imported as web-vitals-soft-navs`.

## Options

<!-- generated: inputs -->

| Input            | Meaning                                                                                   |
| ---------------- | ----------------------------------------------------------------------------------------- |
| `packageManager` | npm, pnpm, yarn or bun; default from package.json packageManager or the lockfile present. |
| `root`           | Repository-relative workspace root; default ".".                                          |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`node-workspace`](../../../packages/extractors/node-workspace/README.md)
library. When your team records conventions in its packages' manifests that
package managers ignore (an architectural layer, an owning team, a deployment
unit), add the convention as a pass that reads each workspace package's manifest
and annotates, groups or relates it. You write this in a small typed program,
run as a custom extractor, without forking the built-in; every package and
dependency keeps its ID. See
[Extending](../../../packages/extractors/workspace-dependencies/README.md#extending).

## What a comparison shows

- **Added or removed packages** — a new dependency with everything it pulls in,
  or a package that is no longer installed.
- **Upgrades and downgrades** shown as modified packages. The
  [`dependencies`](../renderers/graph.md) renderer labels each by which version
  component moved (`Major upgrade`, `Patch downgrade`), and the summary bar
  groups them into clickable filters (`18 major upgrades · 4 patch upgrades`,
  plus how many direct dependencies changed).
- **Source changes**, ahead of everything else: a package now fetched from
  another registry host
  (`Source changed: registry.npmjs.org → npm.example.net`), another kind of
  source (a registry package now from Git), or the same version with other
  contents (a new integrity hash), with or without a version change. A host no
  package came from before is called out (`New source host`), and the summary
  bar counts each (`1 package from a new host · 2 sources changed`). Such a
  package is always drawn, never folded into a summary card.
- **Declaration changes**, such as moving a dependency from `devDependencies` to
  `dependencies` or widening a range from `^1.2.0` to `^1.3.0`.

Unchanged transitive dependencies collapse into summary cards ("12 more
packages") to keep the diff focused; toggle **All packages** to expand them.
Transitive packages that only change with a direct dependency that changes, or
that only move to another version, fold the same way, into the card of the
package that pulls them in. A bundler migration, a major upgrade or a removed
workspace member then leads with its direct changes.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "workspace-dependencies",
  "id": "workspace-dependencies",
  "presentation": {
    "versionAttributes": [
      "version",
      "resolved"
    ]
  },
  "renderer": "dependencies",
  "title": "Workspace dependencies"
}
```

<!-- end generated: definition -->

## Limitations

- Peer dependencies aren't followed transitively because not every package
  manager locks them, and optional dependencies skipped for other platforms are
  omitted.
- Any declaration missing from a stale lockfile has no resolved version and is
  reported in `metadata.unresolved`.
- Because it reads lockfiles rather than querying registries, it doesn't include
  vulnerability data, licenses, or package contents.
- Registries configured outside the repository (a user's `~/.npmrc`, environment
  variables) aren't read, so for pnpm, Yarn Berry and Bun a package's host is
  the repository's configured registry, or the package manager's default.
- Character classes and extended globs in workspace patterns are rejected rather
  than guessed at.
- Keys your team adds to its manifests (a layer, an owner) aren't drawn, unless
  you add them as a convention (see
  [Extending](#extending-it-with-your-conventions)).

## Related

- [`graph`](../renderers/graph.md) — draws this graph using its `dependencies`
  presentation.
- [`cargo-dependencies`](cargo-dependencies.md),
  [`nuget-dependencies`](nuget-dependencies.md) and
  [`python-dependencies`](python-dependencies.md) — the same dependency graph
  for Rust, .NET and Python.
- [`bundler-dependencies`](bundler-dependencies.md),
  [`go-dependencies`](go-dependencies.md) and
  [`mix-dependencies`](mix-dependencies.md) draw the same graph for Ruby, Go and
  Elixir lockfiles.
- [The default comparator](../comparators/default.md) — supports ordering steps
  by dependent count (`order.by: dependents`).

## How it works

See the
[package README](../../../packages/extractors/workspace-dependencies/README.md)
for details on each package manager's resolution rules and the extraction model.

## Build your own

Consider writing a custom extractor when manifests and lockfiles don't capture
what you need:

- **Other package managers or layouts**, such as Bun's `bun.lockb`, monorepo
  project graphs (Nx, Turborepo, Rush), or packages vendored outside
  `node_modules`.
- **Extra metadata**, like workspace team ownership, deployment groupings,
  bundle sizes, or license inventories.
- **File-level granularity**, tracking imports between source files instead of
  packages.

Check the built-in options first: `root` points to a nested workspace, and
`packageManager` disambiguates when multiple lockfiles exist. To flag specific
upgrades as risky, add a comparator file; to visualize the same graph
differently, keep this extractor and write a custom renderer.

**In VS Code**, open the Projections view, select **+ New Projection…**, choose
**Write a custom extractor, renderer or comparator** › **Custom extractor** (or
**Custom extractor and renderer**), and pick a language. That creates the
definition and a starter extractor (`extract.mjs`, `extract.py`, or
`extract.go`) under `.github/projections/<id>/`, paired with the built-in graph
renderer. You can also choose **Ask an agent to write it** and describe what you
want to see.

**With the CLI**, keep this graph's renderer:

```sh
projections init <id> --language node --renderer dependencies
```

An extractor can be any program that prints an extraction. Test changes as you
go with `projections show -p <id> --trust`. An open projection tab picks up your
uncommitted edits ("Your edits") and flags stale results, and the Testing view
runs your projection's checks.
[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and
[Extraction schema](../../guides/schemas.md#extraction-schema) documents the
output format.
