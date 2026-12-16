---
description: "A Swift package's products, targets and dependencies (graph/v0)"
---

# Swift package dependencies — `graph/v0`

Reads a Swift package's graph: its products and targets, each target's
dependencies, the local packages it depends on inside the repository, and the
external packages with the versions `Package.resolved` pins. The user guide is
[its page](../../../docs/builtins/extractors/swift-package-dependencies.md).

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `root` | Repository-relative package directory. Default `"."`. |
| `manifest` | `"static"` (default) reads `Package.swift` without running it; `"dump-package"` runs `swift package dump-package` for each package and requires `--trust`. |
| `manifestJsonPath` | `swift package dump-package` output for the root package, part of each revision. Nothing runs. Local packages are still read statically. |
| `swiftPath` | The Swift executable for `dump-package`. Default `swift`. |

## Reading manifests

[`swift-support`](../swift-support/README.md) holds both readers; each returns
the same model, which the [`swift-packages`](../swift-packages/README.md)
library reads the packages with.

- **Static** (`manifest::statics`): a Swift lexer and a parser for literal
  expressions find the top-level `let package = Package(…)` and evaluate its
  `name`, `products`, `dependencies` and `targets`: string literals, arrays, `+`
  concatenation, implicit member calls (`.target(name:dependencies:path:)`,
  `.product(name:package:condition:)`, `.package(url:from:)`, …), version ranges
  and `Version(1, 2, 3)`, and top-level constants they name. Unconditional
  top-level `+=` and `append` to a constant apply to its uses after them, as
  arrays are values; those to `package.products`, `package.dependencies` and
  `package.targets` apply wherever they are, as the package is an object. Any
  other change to those, or to a target's `dependencies`, `name` or `path`,
  anywhere (in a loop, condition, function or an initializer), and any value
  read from `#if`, interpolation, closures or other operators, fails with the
  line. Following constants is bounded, so a manifest whose constants expand
  without end fails rather than exhausting memory. Requirements are normalized
  as `PackageDescription` does: `from:` and `.upToNextMajor(from:)` to the next
  major version, `.upToNextMinor(from:)` to the next minor one, `a...b` to just
  past `b`'s patch. Identities follow SwiftPM: the last component of the URL or
  path without `.git`, or the registry ID, lowercased.
- **dump-package** (`manifest::dump`): SwiftPM's JSON, with absolute local
  dependency paths made relative to the package's directory
  (`packageKind.root`). The scratch directory is a private one in the revision,
  removed afterwards; nothing is resolved or downloaded.

`Package.resolved` versions 1, 2 and 3 are read (`resolved`).

## Model

<!-- prettier-ignore -->
| Entity | `id` | `kind` | `data` |
|---|---|---|---|
| Target | `swiftpm:<directory>:target:<name>` | `target` | `package`, `type`, `path` when declared |
| Product | `swiftpm:<directory>:product:<name>` | `product` | `package`, `type`, `linkage` (libraries) |
| External package | `swiftpm:package:<identity>` | `external-package` | `source`, `location`, `requirement`, `version`/`revision`/`branch`, `transitive` |

`<directory>` is the package's directory relative to the root package's, `.` for
the root package. A product named without its package (by name, as manifests
before tools version 5.2 may) is the product of the one local package that
declares it; when none or several do, the dependency is unresolved.
Relationships are `includes` (product to target, ID
`includes:<product>:<target>`) and `depends-on` (target to target, product or
package, ID `depends-on:<from>:<to>:<name>`, with `product`, `platforms` and
`traits`). Entities and relationships are sorted by ID. `metadata` lists each
package read (`path`, `name`, `toolsVersion`, how its `manifest` was read), the
`resolved` file, `unresolved` dependencies (`[from ID, name]`) and
`limitations`.

## Extending

The built-in is composable: it is the default composition of the
[`swift-packages`](../swift-packages/README.md) library's passes, `packages`,
`pins`, `graph` and `limitations`. A team's conventions the manifests don't say
(which targets ship, which layer or team a target belongs to) are passes of its
own before or after one of them. The extension is a custom extractor: a small
Rust program that runs the library's `main` with the default composition and
your passes. It draws every other item the built-in draws, under the same IDs:

```rust
use projections_extractor_swift_packages::{PASS_GRAPH, Pass, defaults};

fn main() -> std::process::ExitCode {
    // The package's test targets aren't part of what it ships.
    let shipped = Pass::new("shipped", |dependencies| {
        for package in &mut dependencies.packages {
            package.manifest.targets.retain(|target| target.kind != "test");
        }
        Ok(())
    });
    projections_extractor_swift_packages::main(defaults().before(PASS_GRAPH, [shipped]))
}
```

```json
{
  "id": "swift-packages",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/swift-packages/Cargo.toml"],
    "sources": ["tools/swift-packages"]
  },
  "renderer": "dependencies"
}
```

It runs a command, so it requires `--trust` whatever its inputs, as every custom
extractor does. The [`swift-packages` README](../swift-packages/README.md)
describes the core (`read`, `mode`, the IDs), the passes, and the example its
extension conformance test runs.

## Tests

`tests/output.rs` pins the extraction (or failure) the built-in writes for each
fixture and input in `tests/fixtures/goldens`, byte for byte.

`tests/fixtures/harbor` is a real package with a local package, which SwiftPM
resolved and built: its `Package.resolved` is SwiftPM's.
`tests/fixtures/*.dump.json` are `swift package dump-package` output for each
manifest (Swift 6.4), with the fixtures' directory replaced by `/fixtures`.
`tests/package.rs` checks that the static reader gives exactly SwiftPM's
evaluation of each manifest, compares the extraction with
`harbor.expected.json`, and checks that `tests/fixtures/computed`, whose targets
depend on `#if`, is refused statically and read from its export. None of them
runs Swift. `tests/dump.rs` checks the commands `dump-package` runs, with a
stand-in toolchain. Regenerate the golden files with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-swift-package-dependencies`.

The native test runs the real toolchain and is opt-in:

```sh
PROJECTIONS_NATIVE_SWIFT=1 cargo test -p projections-cli --test native_tools native_swift
```
