# Python dependencies

This extractor maps a Python project (or a uv workspace of them) and the full
transitive dependency tree behind it: what each project declares, what its
lockfile resolves that to, and what those packages pull in. Compared across a
pull request, it shows which dependencies were added, removed, upgraded, or
downgraded—and what pulls them in.

<!-- generated: facts -->

- ID: `python-dependencies`
- Extraction schema: [`graph/v0`](../../reference/schemas/graph.md)
- Drawn by default with: [`dependencies`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `pyproject.toml`, `uv.lock`, `poetry.lock`,
  `pdm.lock`, `requirements*.txt`, `requirements/*.txt`, `**/pyproject.toml`,
  `**/uv.lock`, `**/poetry.lock`, `**/pdm.lock`

<!-- end generated: facts -->

## When to use it

Use this extractor in any Python repository that locks its dependencies with uv,
Poetry or PDM, or pins them in requirements files, when you want to review
dependency changes as a graph instead of wading through a lockfile diff. A new
direct dependency and the transitive packages it brings, a major bump deep in
the tree, or a dependency group growing a new tool all stand out immediately.

Because it only reads manifests and lockfiles, it runs safely on any pull
request without `--trust`, and needs no Python installation.

It covers Python packages only. For Node use
[`workspace-dependencies`](workspace-dependencies.md), for Rust use
[`cargo-dependencies`](cargo-dependencies.md), and for .NET use
[`nuget-dependencies`](nuget-dependencies.md).

## What it reads

- The root `pyproject.toml`: PEP 621 `[project]` dependencies and
  `optional-dependencies`, PEP 735 `[dependency-groups]`, Poetry's
  `[tool.poetry]` dependencies, groups and extras, and PDM's and uv's
  development dependencies. For a uv workspace, every member
  `[tool.uv.workspace]` selects.
- Each project's `requires-python` (or Poetry's `python` constraint) and its
  `[build-system]` table: `build-backend` and the `requires` building it needs.
- One lockfile: `uv.lock` (version 1), `poetry.lock` (lock-version 1.x or 2.x)
  or `pdm.lock` (lock_version 4.x).
- Without a lockfile, pinned requirements files: `requirements*.txt` and
  `requirements/*.txt`, with the files they include. `# via` annotations written
  by `pip-compile` or `uv pip compile` say what pulls each pin in.

The manager is chosen from `inputs.manager`, then the lockfile present (or, with
several, the manager the root `pyproject.toml` configures), then requirements
files. Nothing is installed or executed.

Each project becomes a `project` entity, with the Python versions it supports
(`requiresPython`), its build backend (`buildBackend`) and its build
requirements (`buildRequires`) as fields, and each package it reaches a
`package` with its `version`. Declared dependencies become typed
edges—`dependencies`, an extra's `optionalDependencies`, a group's
`devDependencies`—recording the declared specifier and the resolved version.
Because entity IDs exclude versions, an upgrade appears as a single modified
package rather than a removal and an addition.

## Options

<!-- generated: inputs -->

| Input          | Meaning                                                                                             |
| -------------- | --------------------------------------------------------------------------------------------------- |
| `manager`      | uv, poetry, pdm or requirements; default from the lockfile present.                                 |
| `requirements` | Array of requirements files relative to the root; default requirements*.txt and requirements/*.txt. |
| `root`         | Repository-relative project or workspace root; default ".".                                         |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`python-packages`](../../../packages/extractors/python-packages/README.md)
library. When your packages follow conventions your package manager knows
nothing about, such as the private index your own packages are served from, or
the team that owns each workspace member, recorded in a `[tool.<team>]` table of
its `pyproject.toml`, add them as a pass after the graph is drawn: it can read
each project's whole `pyproject.toml` and the locked package behind each
package. You write this in a small typed program, run as a custom extractor,
without forking the built-in; it keeps every project, package and relationship
the built-in draws, under the same IDs. See
[Extending](../../../packages/extractors/python-dependencies/README.md#extending).

## What a comparison shows

- **Added or removed packages** — a new dependency with everything it pulls in,
  or a package that is no longer locked.
- **Upgrades and downgrades** shown as modified packages. The
  [`dependencies`](../renderers/graph.md) renderer labels each by which version
  component moved (`Major upgrade`, `Patch downgrade`), and the summary bar
  groups them into clickable filters, plus how many direct dependencies changed.
- **Python and build changes** shown as a modified project, each changed field
  with its old and new value: `requiresPython` raised from `>=3.11` to
  `>=3.11.5`, a `buildBackend` switched from `hatchling.build` to
  `setuptools.build_meta`, or a build requirement added to `buildRequires`.
- **Declaration changes**, such as moving a dependency into a dependency group,
  adding an extra, or widening a specifier from `>=1.2` to `>=1.3`.

Unchanged transitive dependencies collapse into summary cards ("12 more
packages") to keep the diff focused; toggle **All packages** to expand them.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "python-dependencies",
  "id": "python-dependencies",
  "presentation": {
    "versionAttributes": [
      "version",
      "resolved"
    ]
  },
  "renderer": "dependencies",
  "title": "Python dependencies"
}
```

<!-- end generated: definition -->

## Limitations

- Environment markers are recorded on each relationship but not evaluated: the
  graph is the lockfile's resolution for every platform and Python version at
  once.
- Every extra and dependency group a project declares is included; a package's
  own extras are followed only where something in the graph requests them.
- Requirements files record no dependency graph: without `# via` annotations
  every pin is a direct dependency, and lines that don't pin one version with
  `==` (ranges, URLs, editable installs) are left out and listed in
  `metadata.skipped`.
- `poetry.lock` and `pdm.lock` don't record which of several locked copies of a
  name a dependency uses, so a dependency on such a name points at every copy.
- Build requirements are recorded as the project's `buildRequires` field, not
  resolved as packages: no lockfile pins them, so the graph doesn't show what
  they pull in.
- Poetry and PDM path dependencies are packages, not projects; only uv
  workspaces have several projects.
- Because it reads lockfiles rather than querying an index, it doesn't include
  vulnerability data, licenses, or package contents.

## Related

- [`graph`](../renderers/graph.md) — draws this graph using its `dependencies`
  presentation.
- [`workspace-dependencies`](workspace-dependencies.md),
  [`cargo-dependencies`](cargo-dependencies.md) and
  [`nuget-dependencies`](nuget-dependencies.md) — the same dependency graph for
  Node, Rust and .NET.
- [`bundler-dependencies`](bundler-dependencies.md),
  [`go-dependencies`](go-dependencies.md) and
  [`mix-dependencies`](mix-dependencies.md) draw the same graph for Ruby, Go and
  Elixir lockfiles.
- [`django-schema`](django-schema.md) — a Django project's models.

## How it works

See the
[package README](../../../packages/extractors/python-dependencies/README.md) for
each lockfile's reading rules and the extraction model.

## Build your own

To add your conventions to this graph, extend the built-in (see
[above](#extending-it-with-your-conventions)). Consider writing a custom
extractor of your own when lockfiles don't capture what you need:

- **Other tools or layouts**, such as Pipenv's `Pipfile.lock`, Conda
  environments, or Pants and Bazel build graphs.
- **One environment**, evaluating markers for a single platform and Python
  version.
- **Module-level granularity**, tracking imports between source files instead of
  packages.

Check the built-in options first: `root` points at a nested project, `manager`
picks one lockfile of several, and `requirements` selects requirements files. To
visualize the same graph differently, keep this extractor and write a custom
renderer.

**With the CLI**, keep this graph's renderer:

```sh
projections init <id> --language python --renderer dependencies
```

[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and
[Extraction schema](../../guides/schemas.md#extraction-schema) documents the
output format.
