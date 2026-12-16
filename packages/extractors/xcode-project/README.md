---
description: "The core of xcode-modules, public so a team composes its own conventions on top"
---

# Xcode project

`projections-extractor-xcode-project` is the core of the
[`xcode-modules`](../xcode-modules/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_xcode_project::extract(cx, projections_extractor_xcode_project::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_xcode_project::main(defaults().after(PASS_TARGETS, [without_tests()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-xcode-project = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `Project::read(path, text)` reads one `.xcodeproj` from its `project.pbxproj`
  (an old-style property list, `parse_plist`): its objects, its source root and
  the project-relative path of every file reference and group, resolved through
  the group tree as Xcode does. `object`, `follow`, `each`, `references` and
  `targets` walk its objects.
- A `Target` is one target of a project read: its entity `id` (`target_id`),
  `name`, product type (`kind`, `product_type`), `module`
  (`PRODUCT_MODULE_NAME`), `sdk` and `configuration`, the targets it names as
  `dependencies` and the targets whose products it `links`, the package
  `products` it uses (each a `ProductDependency` with its `Package`), what its
  Swift sources `imports`, the sources it couldn't read (`unread`) or the
  revision lacks (`missing`), and more `data` for its entity, which a pass of a
  team's own adds to. `read_targets(cx, projects, options)` reads them.
- `build_settings` and `configuration` are a target's build settings in one
  configuration, layered as Xcode layers them, and `expand` expands a setting's
  references; `swift_files` are the Swift files a target compiles.
- `read_pins` is the `Package.resolved` Xcode keeps for a project, and
  `merge_pins` merges the projects' pins: one `Pin` per package, and, for each
  package the projects pin differently, what each project pins (`Conflicts`).
- `local_references(project)` are the local Swift package references of a
  project, `local_folder` resolves one within the repository, and
  `local_references_outside(cx, project)` are those outside it, which aren't
  read.
- `build_graph(targets, pins, projects, imports)` draws the `Graph`: each
  target, each package, what each target depends on, links and imports, and the
  products whose package isn't known (`unresolved`).

## Passes

A `Pass` is a named step over the `Xcode` passes share: the extractor's context
(`cx`), the `options` (configuration and imports), the `projects`, their
`targets`, each project's `resolved` file, the merged `pins` and their
`conflicts`, the `graph`, the `limitations` and more `metadata`. `defaults()`
is, in order:

| Pass          | What it does                                                                                                                                       |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `projects`    | Reads `inputs.imports` and `inputs.configuration`, and each `.xcodeproj` `inputs.projects` names that the revision has (default every one in it).  |
| `targets`     | Finds every target of the projects with its module, the targets it depends on and links, the package products it uses and what its sources import. |
| `pins`        | Reads each project's `Package.resolved` and merges their pins.                                                                                     |
| `graph`       | Draws the targets and packages; a package the projects pin differently shows each project's pin.                                                   |
| `limitations` | Says what the extraction couldn't read: imports read from text, listed sources the revision lacks, and local packages outside the repository.      |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Change the targets after `targets` (leave some out, or add to what their
entities show with `Target::data`); change or add to entities after `graph`; add
a limitation of your own after `limitations`. Items an extension adds use an ID
prefix of its own, never the built-in's (`xcode:`, `swiftpm:package:`,
`depends-on:`, `imports:`).

## Extending

A team's conventions are passes of its own. These leave out test bundles, name
the feature each `<Feature>Kit` framework implements, and mark the team's own
Swift packages, local or published under its organization, internal:

```rust
use projections_extractor_xcode_project::{PASS_GRAPH, PASS_TARGETS, Pass, defaults};
use serde_json::{Value, json};

const TEST_BUNDLES: [&str; 2] = ["bundle.unit-test", "bundle.ui-testing"];
const FEATURE_SUFFIX: &str = "Kit";
const OUR_PACKAGES: &str = "https://github.com/harbor-co/";

fn without_tests() -> Pass {
    Pass::new("without-tests", |xcode| {
        xcode.targets.retain(|target| !TEST_BUNDLES.contains(&target.kind.as_str()));
        Ok(())
    })
}

fn features() -> Pass {
    Pass::new("features", |xcode| {
        for target in &mut xcode.targets {
            if let Some(feature) = target.name.strip_suffix(FEATURE_SUFFIX).filter(|feature| !feature.is_empty()) {
                target.data.insert("feature".into(), feature.into());
            }
        }
        Ok(())
    })
}

fn internal(data: &Value) -> bool {
    data["source"] == "local" || data["location"].as_str().is_some_and(|location| location.starts_with(OUR_PACKAGES))
}

fn ours() -> Pass {
    Pass::new("ours", |xcode| {
        for entity in &mut xcode.graph.entities {
            if entity["kind"] == "external-package" && internal(&entity["data"]) {
                entity["data"]["internal"] = json!(true);
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_xcode_project::main(
        defaults()
            .after(PASS_TARGETS, [without_tests(), features()])
            .after(PASS_GRAPH, [ours()]),
    )
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that every
target, package and relationship the built-in draws is there, unchanged but for
the marks, that the test bundle and what it depends on are left out, and that a
composition naming a pass it doesn't have fails, naming its passes.

## Tests

```sh
cargo test -p projections-extractor-xcode-project
```

The built-in's output, pinned on its fixtures, and its project tests are
[`xcode-modules`](../xcode-modules/README.md#tests)' tests.
