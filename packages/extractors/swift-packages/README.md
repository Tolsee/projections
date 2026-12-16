---
description: "The core of swift-package-dependencies, public so a team composes its own package conventions on top"
---

# Swift packages

`projections-extractor-swift-packages` is the core of the
[`swift-package-dependencies`](../swift-package-dependencies/README.md)
built-in, public so a team can encode its own package conventions on top of it
rather than fork it. The built-in is this crate's default composition:

```rust
projections_extractor_swift_packages::extract(cx, projections_extractor_swift_packages::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_swift_packages::main(defaults().before(PASS_GRAPH, [shipped()]))
}
```

It uses [`swift-support`](../swift-support/README.md) to read manifests and
`Package.resolved`, and re-exports the model it reads them into (`Manifest`,
`Target`, `Product`, `Dependency`, `Requirement`, `Pin`, …), so an extension
needs only this crate and the [Rust extractor SDK](../sdk/README.md). Add them
from this repository at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-swift-packages = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `mode(definition)` says how the definition's inputs read the manifests: a
  `Mode` that is `Static` (`Package.swift` without running it), `DumpPackage`
  (SwiftPM's own evaluation, with trust) or `Imported` (dump-package output the
  revision holds). `requires_trust(inputs)` is the built-in's trust rule.
- `read(cx, root, mode)` reads the package in `root` and, breadth first, every
  local package it depends on inside the project: a `Package` each, with its
  directory (`dir`), its directory relative to the root package's (`place`), its
  `Manifest` and how it was read (`Read`). `statically(cx, dir)` and
  `dumped(cx, top, dir, swift)` read one manifest; `local_dir(dir, path)` is the
  directory a local dependency names, and `join(dir, name)` a file in one.
- `limitations(cx, packages)` names the version-specific manifests
  (`Package@swift-6.0.swift`) that reading the manifests statically leaves out.
- `target_id(package, name)`, `product_id(package, name)` and
  `external_id(identity)` are the IDs the built-in draws. Everything it draws
  starts with `PREFIX` (`swiftpm`); an extension's own items use a prefix of
  their own, so they never collide.

## Passes

A `Pass` is a named step over the `Dependencies` passes share: the extractor's
context (`cx`), the `root` directory and its `mode`, whether the revision has
the package (`present`), the `packages`, the `resolved` file and its `pins`, and
the `entities`, `relationships`, `unresolved` dependencies and `limitations` it
draws. `add_entity`, `link` and `entity` add and change items as the built-in
draws them. `defaults()` is, in order:

| Pass          | What it does                                                                                                     |
| ------------- | ---------------------------------------------------------------------------------------------------------------- |
| `packages`    | Reads the root package's manifest and, breadth first, each local package it depends on, as `mode` says.          |
| `pins`        | Reads the versions the root package's `Package.resolved` pins, when the revision has one.                        |
| `graph`       | Draws each package's targets and products, what each target depends on and the external packages they come from. |
| `limitations` | Names the version-specific manifests a static read left out.                                                     |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change the manifests the graph draws before `graph`; draw what your conventions
mean after it. A revision without the package has no packages, the passes after
`packages` draw nothing, and its extraction is absent.

## Extending

A package's manifest says what SwiftPM builds, not what the team means by it:
which targets ship, or which layer of the app a target belongs to. These two
passes leave the test targets out and put each `…Core` target in the core layer,
a `layer:` entity beside the built-in's `swiftpm:` ones:

```rust
use projections_extractor_swift_packages::{PASS_GRAPH, Pass, defaults, target_id};
use serde_json::json;

fn shipped() -> Pass {
    Pass::new("shipped", |dependencies| {
        for package in &mut dependencies.packages {
            package.manifest.targets.retain(|target| target.kind != "test");
        }
        Ok(())
    })
}

fn layers() -> Pass {
    Pass::new("layers", |dependencies| {
        let mut members = Vec::new();
        for package in &dependencies.packages {
            for target in &package.manifest.targets {
                if target.name.ends_with("Core") {
                    members.push(("layer:core", "core", target_id(package, &target.name)));
                }
            }
        }
        for (id, layer, target) in members {
            if dependencies.entity(id).is_none() {
                dependencies.add_entity(id, "layer", layer, json!({}));
            }
            dependencies.link("in-layer", &target, id);
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_swift_packages::main(defaults().before(PASS_GRAPH, [shipped()]).after(PASS_GRAPH, [layers()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default over the built-in's Harbor
fixture, and checks that every item the built-in draws for the targets it keeps
is there, unchanged.

## Tests

```sh
cargo test -p projections-extractor-swift-packages
```

The built-in's output, pinned on its fixtures, is
[`swift-package-dependencies`](../swift-package-dependencies/README.md#tests)'
test.
