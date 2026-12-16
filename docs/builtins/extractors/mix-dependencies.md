# Mix dependencies

This extractor maps an Elixir project's dependencies as `mix.exs` declares them
and `mix.lock` locks them: the Hex and Git packages, their versions, and what
each pulls in. Compared across a pull request, it shows which packages were
added, removed, upgraded or downgraded, and what pulls them in.

<!-- generated: facts -->

- ID: `mix-dependencies`
- Extraction schema: [`graph/v0`](../../reference/schemas/graph.md)
- Drawn by default with: [`dependencies`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `mix.lock`, `**/mix.lock`

<!-- end generated: facts -->

## When to use it

Use it in a Phoenix application, an Elixir library or an umbrella project that
commits its `mix.lock`, to review dependency changes as a graph rather than a
lockfile diff: a `mix deps.update` that moves Phoenix and LiveView, a new
package and what it brings, or a Git dependency moving to another tag.

It reads `mix.lock` and `mix.exs` as data and never runs them, so it needs no
`--trust`, no Elixir and no network, and reads any revision in history.

## What it reads

- `mix.exs`: the `app`, `version` and `apps_path` its `project` function lists,
  and its `deps` list, each dependency's requirement, `only`, `optional`,
  `in_umbrella` and `path`.
- `mix.lock`: each locked package's version, Hex repository or Git URL and
  commit, build managers, and the dependencies Hex records for it.
- In an umbrella, each application's `mix.exs` under `apps_path`.

Each project (the root, or each umbrella application) is a `project` card named
by its `app`. Each locked package is a `package` with its `version` (Hex) or
locked `revision` and tag or branch (Git). Mix locks one version of each
package, so a package's name is its identity and an upgrade, even across a major
version (LiveView 0.20 to 1.0), is one modified package. An umbrella application
that depends on another (`in_umbrella: true`) points at its card.

## Options

<!-- generated: inputs -->

| Input  | Meaning                                                                                      |
| ------ | -------------------------------------------------------------------------------------------- |
| `root` | Repository-relative project or umbrella directory holding mix.exs and mix.lock; default ".". |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`mix`](../../../packages/extractors/mix/README.md) library. When your packages
follow conventions Mix knows nothing about, such as the Hex organization your
own packages are published in, or the team that owns each umbrella application,
recorded in `mix.exs`'s `project/0`, add them as a pass after the graph is
drawn: it can read each project's `project/0` keyword list and the locked
package behind each package. You write this in a small typed program, run as a
custom extractor, without forking the built-in; it keeps every project, package
and relationship the built-in draws, under the same IDs. See
[Extending](../../../packages/extractors/mix-dependencies/README.md#extending).

## What a comparison shows

- **Added or removed packages**: a new dependency with everything it pulls in,
  or a package that's no longer locked.
- **Upgrades and downgrades** as modified packages, which the
  [`dependencies`](../renderers/graph.md) renderer labels by the part of the
  version that moved and tallies in its summary bar, with how many direct
  dependencies changed.
- **A Git dependency's new commit or tag.**
- **Requirement changes**, such as `{:phoenix_live_view, "~> 0.20.2"}` becoming
  `"~> 1.0.0"`, or a dependency limited to `only: :test`.

Unchanged transitive packages collapse into summary cards ("12 more packages");
toggle **All packages** to expand them.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "mix-dependencies",
  "id": "mix-dependencies",
  "presentation": {
    "versionAttributes": [
      "version",
      "revision"
    ]
  },
  "renderer": "dependencies",
  "title": "Mix dependencies"
}
```

<!-- end generated: definition -->

For a project outside the repository root, set `root` to its directory;
`projections explore` proposes one definition per top-most `mix.lock` when the
root has none.

## Limitations

- `mix.exs` is read, never run. A `deps` list built by code
  (`base() ++ extra()`) can't be read: the project then depends on the locked
  packages no other package depends on, and the extraction says so. A
  requirement written as code (`{:phoenix, @phoenix_version}`) is left out; the
  dependency stays.
- A locked package nothing declared reaches is never drawn as a dependency of
  the project. When every declaration was read (each `mix.exs` and its `deps`,
  every path dependency's project) and no Git dependency is locked, it is a
  stale entry Mix doesn't install (left by a removed dependency, or one a
  package stopped needing): it is left out and listed in `metadata.stale`.
  Otherwise it may be what a Git dependency (whose dependencies `mix.lock`
  doesn't record), a path dependency outside the project or an unreadable `deps`
  list needs, so it is drawn unconnected and marked `unreferenced`.
- Every dependency is included whatever its environment (`only: :test` is
  recorded on the relationship) or target.
- Because it reads the lockfile rather than querying Hex, it doesn't include
  vulnerability data, licenses or package contents.

## Related

- [`graph`](../renderers/graph.md): draws this graph with its `dependencies`
  presentation.
- [`workspace-dependencies`](workspace-dependencies.md),
  [`cargo-dependencies`](cargo-dependencies.md),
  [`nuget-dependencies`](nuget-dependencies.md),
  [`python-dependencies`](python-dependencies.md),
  [`bundler-dependencies`](bundler-dependencies.md) and
  [`go-dependencies`](go-dependencies.md): the same dependency graph for other
  ecosystems.

## How it works

See the
[package README](../../../packages/extractors/mix-dependencies/README.md) for
the reading rules and the extraction model.

## Build your own

To add your conventions to this graph, extend the built-in (see
[above](#extending-it-with-your-conventions)). Consider a custom extractor of
your own when you need what reading can't follow: a `deps` list built by code,
one environment's dependencies, or the applications a release starts. Running
`mix deps.tree` in an extractor that declares `--trust` gives Mix's own view. To
draw the same graph differently, keep this extractor and write a custom
renderer.

[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and
[Extraction schema](../../guides/schemas.md#extraction-schema) documents the
output format.
