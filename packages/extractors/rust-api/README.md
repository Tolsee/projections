---
description: "The core of rust-public-api, public so a team composes its own API conventions on top"
---

# Rust API

`projections-extractor-rust-api` is the core of the
[`rust-public-api`](../rust-public-api/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_rust_api::extract(cx, projections_extractor_rust_api::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_rust_api::main(defaults().after(PASS_DECLARATIONS, [stable_only()]))
}
```

It runs the project's own `cargo rustdoc` with a nightly toolchain, or imports
rustdoc JSON, and uses the [Rust extractor SDK](../sdk/README.md). Add it from
this repository at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-rust-api = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

The [`rust-public-api` README](../rust-public-api/README.md) describes what is
read and how: the model, re-exports and the contract facts. What a pass works
with is public:

- `Api` is what the passes build: the `documentation` (the crate's rustdoc JSON,
  `dependencies` for the crates its re-exports expand, what couldn't be
  documented, and the directory span paths are relative to), then the
  `entities`, `relationships` and `metadata` of the extraction. A revision
  without the crate has its `absent` extraction instead.
- `Api::item(id)` is the rustdoc item entity `id` is drawn from, as its
  document's `index` holds it: its `docs`, `attrs`, `deprecation` and `inner`,
  which the extraction doesn't carry.
- `Api::retain(keep)` keeps the declarations `keep` accepts and drops every
  other one with all it contains (a module's items, a type's fields, methods and
  implementations, a trait's items) and the relationships to and from them.
- `convert(document, dependencies, base)` converts rustdoc JSON into the
  extraction with each entity's rustdoc item (`Converted`); `api` is the
  extraction alone. `FORMAT_VERSIONS` is the rustdoc JSON formats it reads.
- `rustdoc(root, definition, cx)` documents a package with `cargo rustdoc`, as
  the built-in does, into a `Documentation`.

## Passes

`defaults()` runs these passes over an `Api`, in order:

| Pass                                 | What it does                                                                                                                                                                                                                                                                   |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `rustdoc` (`PASS_RUSTDOC`)           | Imports `inputs.rustdocJson`, or runs `cargo rustdoc` for the package's library, then for each crate its glob re-exports, or named re-exports of a workspace crate, read from. A revision without the manifest, the file or the package is absent, and later passes do nothing |
| `declarations` (`PASS_DECLARATIONS`) | Converts the rustdoc JSON into the crate's public declarations and the `contains` relationships between them, with what couldn't be documented among its limitations                                                                                                           |

`Passes` puts a pass of a team's own `before` or `after` a named one, `replace`s
one or runs `without` one; a composition naming a pass it lacks fails, listing
the passes it has. `extract(cx, passes)` runs a composition and writes the
extraction, `main(passes)` runs it as an extractor process.

## Extending

A team's conventions are passes after `declarations`. They read each
declaration's rustdoc item (`Api::item`) for what the team marks it with, and
keep, drop or annotate it. This one hides what a team documents as unstable,
with everything it contains:

```rust
use projections_extractor_rust_api::{PASS_DECLARATIONS, Pass, defaults};

fn main() -> std::process::ExitCode {
    let stable_only = Pass::new("stable-only", |api| {
        api.retain(|api, entity| {
            let docs = entity["id"].as_str().and_then(|id| api.item(id)).and_then(|item| item["docs"].as_str());
            !docs.is_some_and(|docs| docs.starts_with("**Unstable:**"))
        });
        Ok(())
    });
    projections_extractor_rust_api::main(defaults().after(PASS_DECLARATIONS, [stable_only]))
}
```

Every other declaration is the built-in's, under the same ID, so a comparison
with the built-in's extraction lines up. `tests/extend.rs` is this extension's
conformance test, on `tests/fixtures/conventions` (a queue client with an
unstable module and method and a deprecated type) read from the rustdoc JSON
nightly-2026-09-17 wrote for it: it checks what it hides and that the rest is
unchanged, that `Api::item` is the entity's own item, and that a composition
naming a pass it lacks fails.

## Tests

`cargo test -p projections-extractor-rust-api` runs the model's and Cargo runs'
unit tests (`src/tests.rs`, with a simulated Cargo) and the conformance test
(`tests/extend.rs`). The built-in's own tests, with its fixtures and golden
outputs, are in [`rust-public-api`](../rust-public-api/README.md).
