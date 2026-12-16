---
description: "Xcode targets, module names, dependencies and imports (graph/v0)"
---

# Xcode modules — `graph/v0`

Reads Xcode projects (`.xcodeproj`) without Xcode: targets, their
`PRODUCT_MODULE_NAME`, target dependencies (explicit and linked), Swift package
products with `Package.resolved` versions, and the modules each target's Swift
sources import. The user guide is
[its page](../../../docs/builtins/extractors/xcode-modules.md).

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `projects` | Array of `.xcodeproj` paths. Default: every one in the revision. |
| `configuration` | The build configuration whose settings name modules. Default: each target's configuration list's default. |
| `imports` | Whether to read the Swift sources' imports. Default `true`. |

## How it reads a project

The readers are the [`xcode-project`](../xcode-project/README.md) library's
modules:

- `plist`: `project.pbxproj` is an old-style (OpenStep) property list, parsed
  into JSON values.
- `project`: every file reference's and group's project-relative path, through
  the group tree from the main group: `<group>` paths are relative to the
  enclosing group, `SOURCE_ROOT` to the project's source root (its directory
  with `projectDirPath`); other source trees (`BUILT_PRODUCTS_DIR`, `SDKROOT`,
  absolute paths) and paths outside the repository aren't followed.
- `settings`: a target's settings in one configuration: defaults (`TARGET_NAME`,
  `PRODUCT_NAME = $(TARGET_NAME)`,
  `PRODUCT_MODULE_NAME = $(PRODUCT_NAME:c99extidentifier)`, `PROJECT_NAME`),
  then the project's xcconfig (with its `#include`s) and settings, then the
  target's; `$(inherited)` takes the layer below. References expand recursively;
  an unknown setting or modifier leaves the value unresolved. xcconfig lines are
  logical lines: `//` comments are removed and a trailing `\` continues a line.
- `sources`: Swift files from the Sources build phase and from synchronized
  folders (`fileSystemSynchronizedGroups`), less the
  `PBXFileSystemSynchronizedBuildFileExceptionSet` entries for the target. A
  listed file the revision doesn't have (generated, or ignored by Git) isn't
  read: it is listed in `missingSources` and noted in `limitations`.
- `targets`: explicit dependencies (`PBXTargetDependency`, through a container
  proxy into another project read here) and linked products (the Frameworks
  build phase, through a reference proxy for another project's).
- `packages`: `XCSwiftPackageProductDependency` and its
  `XCRemoteSwiftPackageReference` (requirement normalized as SwiftPM does) or
  `XCLocalSwiftPackageReference`.
- `locals`: the local packages a project refers to (package references and
  folders holding a `Package.swift`), read without running their manifests, so a
  product listed without its package is attributed to the one that declares it.
  Local package references outside the repository are noted in
  `metadata.limitations`. Products explicitly linked to those references remain
  unresolved, and the remaining target graph is retained.
- `pins`: each project's `Package.resolved`; a package projects pin differently
  keeps every project's pin.

[`swift-support`](../swift-support/README.md) reads imports and
`Package.resolved`, and builds the package entities.

## Model

<!-- prettier-ignore -->
| Entity | `id` | `kind` | `data` |
|---|---|---|---|
| Target | `xcode:<project path>:target:<name>` | `target` | `project`, `type`, `module`, `sdk`, `configuration`, `imports` |
| Package | `swiftpm:package:<identity>` | `external-package` | `source`, `location`, `requirement`, `version`/`revision`/`branch` (or, pinned differently by projects, `resolved` per project), `transitive` |

Relationships: `depends-on` between targets (`explicit`, `linked`, `imported`,
`conditional`, `testable`), `imports` between targets when only imported, and
`depends-on` to packages (`product`, `imported`). `metadata` lists the
`projects` (`path`, `objectVersion`, `resolved`), `unresolvedModules`,
`unresolved` (`[target ID, product]`), `unreadSources` (`{file, reason}`),
`missingSources` (listed sources the revision lacks) and `limitations`.

## Extending

A convention of your own, such as leaving out test bundles, naming the feature
each `<Feature>Kit` framework implements or marking your organization's own
Swift packages, is a pass over the targets or the graph the built-in reads. The
extension is a custom extractor: a small Rust program that runs the
[`xcode-project`](../xcode-project/README.md) library's `main` with the default
composition and your pass. It draws every target and package the built-in draws,
under the same IDs, with what your pass changes:

```rust
use projections_extractor_xcode_project::{PASS_TARGETS, Pass, defaults};

fn main() -> std::process::ExitCode {
    // Test bundles aren't drawn: the team's reviews are about what ships.
    let without_tests = Pass::new("without-tests", |xcode| {
        xcode
            .targets
            .retain(|target| !matches!(target.kind.as_str(), "bundle.unit-test" | "bundle.ui-testing"));
        Ok(())
    });
    projections_extractor_xcode_project::main(defaults().after(PASS_TARGETS, [without_tests]))
}
```

```json
{
  "id": "xcode",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/xcode-modules/Cargo.toml"],
    "sources": ["tools/xcode-modules"]
  },
  "renderer": "dependencies"
}
```

The [`xcode-project` README](../xcode-project/README.md) describes the project
model, the passes and the complete example its extension conformance test runs.

## Tests

`tests/fixtures/harbor-app` is an Xcode 16 project (object version 77): an app
whose sources are a synchronized folder with an exception, a framework with
classic groups, a framework whose target name has a space and whose
configuration is based on an xcconfig, a unit test bundle, and a remote and a
local Swift package. `xcodebuild` lists, builds and reports its build settings
(Xcode 27.2); Xcode wrote its `Package.resolved`. `tests/project.rs` compares
the extraction with `harbor-app.expected.json` and asserts the module names
`xcodebuild -showBuildSettings` reports. Regenerate the golden file with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-xcode-modules`.
`tests/output.rs` pins the extraction (or failure) for each fixture and input in
`tests/fixtures/goldens`, byte for byte: every input, several projects pinning a
package differently, a revision without a project, a local package outside the
repository and listed sources the revision lacks.

The native test, on macOS with Xcode, checks every target's module name against
`xcodebuild -showBuildSettings -json`:

```sh
PROJECTIONS_NATIVE_XCODE=1 cargo test -p projections-cli --test native_tools native_xcode
```
