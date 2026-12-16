# Rust public API

This extractor captures the public API of a Rust library crate—every item
reachable from the crate root through public modules and re-exports, along with
its signature—by reading rustdoc's JSON output. Compared across a pull request,
it answers a practical question: what did this change add, remove, or alter in
the public API, and does it require a major version bump?

<!-- generated: facts -->

- ID: `rust-public-api`
- Extraction schema: [`api/v0`](../../reference/schemas/api.md)
- Drawn by default with: [`api`](../renderers/api.md)
- Needs `--trust`: When it runs ecosystem tools or repository code
  (`when-executing-tools`)
- Default timeout: 5 minutes (`execution.timeoutMs` 300000)
- Suggested when the repository has: `Cargo.toml`, `**/Cargo.toml`

<!-- end generated: facts -->

When you run `projections explore` in a repository whose root `Cargo.toml` is a
package, it proposes one projection for that package. When the root is a virtual
workspace manifest (or the crates live in subdirectories), `cargo rustdoc` needs
a package to document, so explore proposes one projection per library crate
instead, with `inputs.package` set to the crate's name. It proposes every
library crate, those the most other crates depend on first; `explore --sweep`
then extracts only the 5 whose files the window's changes touched most, and
lists the rest as not swept, so proposing them costs nothing. Past 50 crates (a
safety cap for very large workspaces), explore lists the rest under
`notProposed`, each with the reason: to document one, adopt another crate's
projection and change its `inputs.package`.

Each proposal documents its crate the way docs.rs does. When the crate's
`Cargo.toml` has a `[package.metadata.docs.rs]` table, explore copies its
`features`, `all-features` and `no-default-features` into the inputs of the same
names, and the `--cfg` flags of its `rustc-args` and `rustdoc-args` (such as
`--cfg tokio_unstable`) into `rustflags` and `rustdocflags`. Like docs.rs,
`rustdocflags` always starts with `--cfg docsrs`, so items gated on `docsrs` are
documented. (docs.rs also reads the table when it's quoted as
`[package.metadata."docs.rs"]`, and so does explore.) It follows the table
exactly and never enables every feature on its own, because some crates have
features that can't be enabled together. A crate without the table is proposed
with its default features.

## When to use it

Use this extractor for Rust library crates when you want to review API changes
as items and signatures instead of scanning raw source diffs—like a new public
field on a struct, a new enum variant, a trait gaining a method, or a type
losing `Send`. Pair it with the
[`api-compatibility`](#classify-changes-as-breaking) comparator file to classify
each change according to the
[Cargo SemVer reference](https://doc.rust-lang.org/cargo/reference/semver.html).

Because it runs rustdoc, it requires a nightly toolchain and `--trust` (see
[What it reads](#what-it-reads)). Each projection documents a single library
crate; binaries have no public API here. For other languages, see
[`typescript-public-api`](typescript-public-api.md),
[`go-public-api`](go-public-api.md), or
[`dotnet-public-api`](dotnet-public-api.md). To inspect the crates your
workspace depends on instead, use [`cargo-dependencies`](cargo-dependencies.md).

## What it reads

By default, the extractor runs the project's `cargo rustdoc --lib` against the
manifest at `manifestPath` (defaulting to `Cargo.toml`, and targeting `package`
in a workspace) with your chosen features, then parses the JSON documentation
rustdoc emits. `rustflags` and `rustdocflags` (lists of flags, such as
`["--cfg", "tokio_unstable"]`) reach rustc for every crate built and rustdoc, as
Cargo's `CARGO_ENCODED_RUSTFLAGS` and `CARGO_ENCODED_RUSTDOCFLAGS`; set, either
one replaces any `RUSTFLAGS` or `RUSTDOCFLAGS` and `build.rustflags` or
`build.rustdocflags` configuration.

- **A nightly toolchain.** Because rustdoc's JSON format is unstable,
  `toolchain` specifies a rustup nightly passed via `RUSTUP_TOOLCHAIN`. The
  starter definition uses `nightly`, though pinning a date like
  `nightly-2026-09-17` ensures every revision is parsed consistently.
  Projections never installs toolchains for you: rustup's automatic install is
  turned off for the extraction, so a toolchain that isn't installed fails with
  the command that installs it, and `projections doctor` names it first.
  Pointing it at a stable toolchain fails with instructions for picking a
  nightly.
- **Format 61 only.** It reads rustdoc JSON format 61 (from nightly-2026-09-17)
  and fails with the supported range on other versions rather than misreading
  them.
- **`--trust` and environment setup.** Generating docs compiles build scripts
  and proc macros, so `--trust` is required. Because extractors only see
  environment variables explicitly allowed by the definition, the starter
  definition grants `HOME`, `USERPROFILE`, `RUSTUP_HOME` and `CARGO_HOME` in
  `execution.environment` so rustup and Cargo can find toolchains and caches. It
  defaults to five minutes, for a cold build; set `execution.timeoutMs` (up to
  3600000, an hour) to give a slower machine longer or to stop sooner.
- **Pre-generated JSON.** If you set `rustdocJson`, the extractor reads that
  file from each revision instead—nothing executes and no trust is required.

Every public item becomes an entity: `crate`, `module`, `struct`, `union`,
`enum`, `variant`, `field`, `trait` (and its associated items), `function`,
`method`, `constant`, `static`, `type`, `macro`, `re-export`, and `impl` for
trait implementations—including auto traits (`Send`, `Sync`, `Unpin`,
`UnwindSafe`, and `RefUnwindSafe`).

IDs use public paths (`rust:throttle::Limiter::check`,
`rust:throttle::Limiter: Send`), so moving a definition between files without
changing its public path produces no diff, while a type losing `Send` appears as
a removed implementation. An implementation is listed once, under the type that
implements it, even though rustdoc also lists it under each crate type its
trait's arguments name: `impl From<Router> for Nested` is `Nested`'s alone. One
for a reference, a `Box` or a `Pin` of the type, or for a foreign type, is
listed under the crate type it names, with the implementing type in its ID
(`rust:throttle::Limiter: From<Limiter> for String`). Blanket implementations
(for `T`, `&T`, `Box<T>` or `Pin<T>`) and `#[doc(hidden)]` items are excluded.
Each item also stores contract metadata (`#[non_exhaustive]`, private fields,
defaults, `repr`, function qualifiers) used by the `api-compatibility` rules.

A re-export of another crate is documented in one of two ways. Glob re-exports
(`pub use inner::*` or `pub use inner::module::*`), such as a facade crate over
a builder crate, expand into that crate's items, as rustdoc's HTML shows them.
Named re-exports (`pub use sibling::{serve, Limiter};`) of a crate in the same
Cargo workspace expand too: each name gets the item's full declaration, with its
fields, variants, methods, trait items and implementations, as if the
re-exporting crate declared it. Either way, each item is identified by the path
users import it from (`rust:facade::serve::Limiter`, not
`rust:sibling::Limiter`), and an item that is both glob- and explicitly
re-exported appears once.

Each item that comes from another crate this way records where it came from in a
`reexportedFrom` attribute (`data.attributes`): the crate and the first public
path that crate exports it at (`sibling::Limiter`, even when a private module
defines it). So moving items from a crate into a sibling crate it re-exports
them from doesn't change their IDs or signatures: the comparison shows one
`reexportedFrom` change for each moved item, and later changes to them inside
the sibling show up in this crate's API.

Named re-exports of a crate outside the workspace, such as a registry crate
(`pub use http::StatusCode;`), aren't expanded: each stays a single `re-export`
entity whose `source` is the path it re-exports. (When a glob re-export already
documents that crate, its named re-exports expand too.) So does a named
re-export of an enum's variant (`pub use sibling::Mode::Fast;`), which is
declared only with its enum.

As in Rust, the module's own names hide a glob's items of the same name and
namespace; a name that two glob re-exports bring for different items is
ambiguous, so it's left out and listed in `metadata.limitations`. To expand
re-exports, the extractor runs `cargo metadata` and documents each crate with
`cargo rustdoc` in the same target directory, so the dependencies it has already
compiled are reused: every crate a glob re-exports, whether it's a workspace
member or a registry crate, and every workspace member a named re-export reads
from, for at most eight crates in all. When no re-export reads from a crate it
could expand, it documents only the one crate. A crate it can't document (the
standard library, or one whose documentation fails to build) leaves its glob
re-export a single `re-export` entity (`rust:facade::*`) and its named
re-exports `re-export` entities, and `metadata.limitations` says why. An
imported `rustdocJson` has no other crates' JSON, so its glob re-exports of
other crates are always limitations, and its named re-exports stay `re-export`
entities.

## Options

<!-- generated: inputs -->

| Input               | Meaning                                                        |
| ------------------- | -------------------------------------------------------------- |
| `allFeatures`       | Enable every feature.                                          |
| `cargoPath`         | Cargo executable.                                              |
| `features`          | Features to enable.                                            |
| `manifestPath`      | Cargo.toml path; default Cargo.toml.                           |
| `noDefaultFeatures` | Disable default features.                                      |
| `package`           | Package to document in a workspace.                            |
| `rustdocJson`       | Pre-generated rustdoc JSON file; otherwise runs cargo rustdoc. |
| `rustdocflags`      | rustdoc flags, such as a --cfg.                                |
| `rustflags`         | rustc flags for every crate built, such as a --cfg.            |
| `toolchain`         | rustup toolchain with rustdoc JSON, such as a pinned nightly.  |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`rust-api`](../../../packages/extractors/rust-api/README.md) library. When your
team marks API that isn't covered by its compatibility promise in ways rustdoc
doesn't model (a doc comment that starts with `**Unstable:**`, a `__private`
module, an experimental type), add the convention as a pass that reads each
declaration's rustdoc item and keeps, drops or annotates it. You write this in a
small typed program, run as a custom extractor, without forking the built-in;
every other declaration is the built-in's, under the same ID. See
[Extending](../../../packages/extractors/rust-public-api/README.md#extending).

## What a comparison shows

The [`api`](../renderers/api.md) renderer displays every item and its signature
either side by side or as a unified diff:

- **Added, removed, or modified items**, each with an inline signature diff.
- **Renames**, when declared in the definition's `correspondence` (otherwise,
  moving an item to a different public path shows up as a removal and an
  addition).

The summary bar tallies declarations and deltas (`36 declarations +10 −1 ~6`).

### Classify changes as breaking

The default comparator tells you _that_ an item changed. To see whether a change
is major, minor, or patch, name the built-in
[`api-compatibility`](../../../packages/comparators/api-compatibility/README.md)
comparator, which ships with the CLI. `projections explore` proposes this
extractor with it, so an adopted definition already names it:

```json
{
  "id": "api",
  "title": "Public API",
  "extractor": "rust-public-api",
  "renderer": "api",
  "inputs": {"toolchain": "nightly-2026-09-17"},
  "comparator": "api-compatibility"
}
```

With that comparator enabled, every change is classified as `breaking`,
`additive`, `compatible`, or `unknown`, complete with a reason and the matching
SemVer reference rule:

- **Breaking** — removing a public item, field, variant, or trait implementation
  (`item-remove`); adding a variant to an exhaustive enum (`enum-variant-new`);
  adding a public field to a struct with no private fields; adding
  `#[non_exhaustive]`; adding a required item without a default to an unsealed
  trait (`trait-new-item-no-default`); changing a function's parameter count
  (`fn-change-arity`); making a function `unsafe`; changing a `repr`; or
  changing a non-generic type (`type-changed`).
- **Additive** — adding a new public item (`item-new`) or adding a trait item
  with a default implementation.
- **Compatible** — adding a generic parameter with a default, removing `unsafe`
  from a function, or renaming a parameter (`parameter-renamed`, since Rust has
  no named arguments).
- **Unknown** — type changes involving generics, altered trait bounds, or a
  changed constant value (which only breaks callers using it in type position).

The summary bar then groups counts by severity, breaking changes first
(`2 breaking changes · 5 additive changes`), with each count acting as a filter.
The diff puts breaking changes at the top with their reasons, and you can hide
everything else with the **Breaking only** control (`breakingOnly` in
`presentation.rendererOptions`). The counts are also in
`metadata.compatibility.counts` for tools that report on them. See
[API compatibility](../../models/api-compatibility.md#rust-the-cargo-semver-reference)
for the complete rule list.

## Start from this definition

<!-- generated: definition -->

```json
{
  "comparator": "api-compatibility",
  "execution": {
    "environment": [
      "HOME",
      "USERPROFILE",
      "RUSTUP_HOME",
      "CARGO_HOME"
    ]
  },
  "extractor": "rust-public-api",
  "id": "rust-public-api",
  "inputs": {
    "toolchain": "nightly"
  },
  "presentation": {
    "versionAttributes": [
      "value"
    ]
  },
  "renderer": "api",
  "title": "Rust public API"
}
```

<!-- end generated: definition -->

## Limitations

- Each projection covers one crate, one feature set, and the host machine's
  target platform; items behind other features or `cfg` flags aren't included.
- Markers your team gives its API (an unstable doc comment, a `__private`
  module) don't change what is public, unless you add them as a convention (see
  [Extending](#extending-it-with-your-conventions)).
- Compatibility checks reproduce the Cargo SemVer reference rules over rustdoc's
  output rather than running cargo-semver-checks directly, so generic bound
  changes and layout details beyond `repr` come back as `unknown`, and Cargo
  features aren't compared.
- Because rustdoc's JSON format evolves frequently, a newer or older toolchain
  will fail until Projections adds support—pin your nightly version to avoid
  surprises.
- Every revision runs a full documentation build, making this slower than
  manifest-only extractors.

## Related

- [`api`](../renderers/api.md) — the renderer that displays the API diff.
- [`api-compatibility`](../../../packages/comparators/api-compatibility/README.md)
  — the compatibility comparator file, built on
  [the default comparator](../comparators/default.md).
- [`typescript-public-api`](typescript-public-api.md),
  [`go-public-api`](go-public-api.md), and
  [`dotnet-public-api`](dotnet-public-api.md) — the same API model for other
  languages.
- [`cargo-dependencies`](cargo-dependencies.md) — your crate's resolved
  dependencies.

## How it works

See the [package README](../../../packages/extractors/rust-public-api/README.md)
for details on rustdoc requirements and what each item kind records.

## Build your own

Consider writing a custom extractor when rustdoc's public items aren't the
surface you need to track:

- **A different API surface**, such as a C ABI exported with `#[no_mangle]` and
  `cbindgen`, WebAssembly exports, a generated gRPC or OpenAPI contract, or a
  binary's CLI flags.
- **Metadata rustdoc doesn't capture**, like stability tiers, items behind an
  `unstable` feature, per-item MSRV, or code owners.
- **Workspace-wide granularity**, emitting one entity per crate across a whole
  workspace.

Before writing one from scratch, check the built-in options: `package`,
`features`, `allFeatures`, `noDefaultFeatures`, `rustflags`, and `rustdocflags`
control what gets documented, and `rustdocJson` lets you reuse JSON your CI
already builds. If you want different breaking-change rules (for instance, a
pre-1.0 policy), copy `api-compatibility.comparator.yaml` into the repository,
edit it and name its path as the comparator; to visualize the API differently,
keep this extractor and write a custom renderer.

**In VS Code**, open the Projections view, select **+ New Projection…**, choose
**Write a custom extractor, renderer or comparator** › **Custom extractor** (or
**Custom extractor and renderer**), and pick a language (your repository's
toolchain, Node.js, Python, or Go). That creates the definition and a starter
extractor under `.github/projections/<id>/` paired with the built-in graph
renderer. You can also choose **Ask an agent to write it** and describe what you
want to see.

**With the CLI**, keep the `api` renderer:

```sh
projections init <id> --language node --renderer api
```

Any extractor that emits `api/v0` declarations with a `data.signature` works
with the `api` renderer. Test changes as you go with
`projections show -p <id> --trust`. An open projection tab uses your uncommitted
edits ("Your edits") and flags stale results, and the Testing view runs your
projection's checks.
[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and
[Extraction schema](../../guides/schemas.md#extraction-schema) documents the
output format.
