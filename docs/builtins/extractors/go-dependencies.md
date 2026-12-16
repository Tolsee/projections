# Go dependencies

This extractor maps the modules a Go module requires, as its `go.mod` records
them: direct and indirect requirements with their versions, replacements and
exclusions. Compared across a pull request, it shows which modules were added,
removed, upgraded or downgraded.

<!-- generated: facts -->

- ID: `go-dependencies`
- Extraction schema: [`graph/v0`](../../reference/schemas/graph.md)
- Drawn by default with: [`dependencies`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `go.mod`, `**/go.mod`

<!-- end generated: facts -->

## When to use it

Use it in a Go command-line tool, service or library to review dependency
changes as a graph rather than a `go.mod` and `go.sum` diff: a new direct
dependency, the indirect modules a `go get -u` moved, a replacement pointing at
a fork, or a module crossing a major version (`go-github/v62` to `/v72`).

It only reads `go.mod`, so it runs on any pull request without `--trust`, needs
no Go toolchain and downloads nothing. For a module's exported API, use
[`go-public-api`](go-public-api.md) beside it.

## What it reads

`go.mod`'s `module`, `go`, `toolchain`, `require`, `replace`, `exclude` and
`tool` directives, alone or in blocks. Since Go 1.17, `go.mod` lists every
module the build needs, marking those the module doesn't import itself
`// indirect`, and the versions it lists are the ones the go command selects.

The module is a `project` card named by its module path, carrying its `go` and
`toolchain` versions, its `tool` packages and its exclusions. Each required
module is a `package` with its `version`, and the `replace` that applies to it.
The module's requirement of it (`depends-on`) carries the version it requires
too, and `indirect` when go.mod marks it so. A module path is the module's
identity, and from v2 on it carries the major version, so a new major version is
another module, as it is to Go, while an update within one is one modified
package.

## Options

<!-- generated: inputs -->

| Input    | Meaning                                                   |
| -------- | --------------------------------------------------------- |
| `module` | Repository-relative directory of the go.mod; default ".". |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`go-modules`](../../../packages/extractors/go-modules/README.md) library. When
your organisation has conventions of its own, such as marking the modules it
publishes or leaving out sibling modules of the repository that have projections
of their own, add them as a pass over the requirements the built-in lists. You
write this in a small typed program, run as a custom extractor, without forking
the built-in; it keeps every module the built-in draws, under the same IDs. See
[Extending](../../../packages/extractors/go-dependencies/README.md#extending).

## What a comparison shows

- **Added or removed modules**, direct or indirect.
- **Upgrades and downgrades** as modified packages, which the
  [`dependencies`](../renderers/graph.md) renderer labels by the part of the
  version that moved and tallies in its summary bar, with how many direct
  dependencies changed. Each also modifies the module's requirement of it, so a
  change to indirect requirements alone still shows the module as changed.
- **Replacements** added, removed or retargeted, as modified packages.
- **The module's `go` and `toolchain` versions, tools and exclusions**, as a
  modified project.

Indirect requirements fold into the module's summary card ("27 more packages"),
which carries their upgrades, and the module's card holds them ("1 change
below"); one added or removed shows on its own. Toggle **All packages** to
expand them.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "go-dependencies",
  "id": "go-dependencies",
  "presentation": {
    "versionAttributes": [
      "version",
      "replace",
      "go",
      "toolchain"
    ]
  },
  "renderer": "dependencies",
  "title": "Go dependencies"
}
```

<!-- end generated: definition -->

For a module outside the repository root, set `module` to its directory.
`projections explore` proposes the root module alone when there is one (its
nested modules are its own business), and otherwise one definition per module.

## Limitations

- `go.mod` records which modules the main module requires, not which module
  requires which, so indirect requirements are drawn from the module, marked
  indirect, rather than from the module that needs them.
- `go.sum`, `go.work` and `vendor/modules.txt` aren't read; each module of a
  workspace is a definition of its own.
- A `go.mod` older than Go 1.17 may leave out indirect requirements; the
  extraction says so.
- Because it reads `go.mod` rather than querying a module proxy, it doesn't
  include vulnerability data, licenses or module contents.

## Related

- [`graph`](../renderers/graph.md): draws this graph with its `dependencies`
  presentation.
- [`workspace-dependencies`](workspace-dependencies.md),
  [`cargo-dependencies`](cargo-dependencies.md),
  [`nuget-dependencies`](nuget-dependencies.md),
  [`python-dependencies`](python-dependencies.md),
  [`bundler-dependencies`](bundler-dependencies.md) and
  [`mix-dependencies`](mix-dependencies.md): the same dependency graph for other
  ecosystems.
- [`go-public-api`](go-public-api.md): the module's exported API.

## How it works

See the [package README](../../../packages/extractors/go-dependencies/README.md)
for the reading rules and the extraction model.

## Build your own

Consider a custom extractor when you need the full module graph (which module
requires which, from `go mod graph`, with the module cache), package-level
imports, or one build's dependencies (`go list -deps` for a platform). To draw
the same graph differently, keep this extractor and write a custom renderer.

[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and
[Extraction schema](../../guides/schemas.md#extraction-schema) documents the
output format.
