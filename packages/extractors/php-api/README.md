---
description: "The core of php-public-api, public so a team composes its own API conventions on top"
---

# PHP API

`projections-extractor-php-api` is the core of the
[`php-public-api`](../php-public-api/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_php_api::extract(cx, projections_extractor_php_api::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_php_api::main(defaults().after(PASS_PARSE, [stable_only()]))
}
```

It reads PHP itself, without PHP, and uses the
[Rust extractor SDK](../sdk/README.md). Add it from this repository at the
release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-php-api = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `src/composer.rs` reads `composer.json`: the directories and files its
  `autoload` names (`psr-4`, `psr-0`, `classmap`, `files`), less
  `exclude-from-classmap`, `autoload-dev`'s paths and directories that ship no
  code (`vendor`, `tests`, `Tests`, `test`, `node_modules`, hidden ones), as
  `sources`; and whether the package is a library (`classify`).
  `projections explore` calls the same rules through the catalog's `candidacy`
  to tell a library from an application.
- `src/lex.rs` splits a file into tokens: inline HTML skipped, comments dropped
  but the doc comment before a token kept on it, strings, heredocs and nowdocs
  whole, qualified names as one token.
- `src/parse.rs` reads a file's declarations from its tokens: namespaces
  (`namespace A;` and braced), classes, interfaces, traits and enums with their
  members, functions and namespace constants, including those inside a control
  block (`if (! function_exists('collect')) { … }`). Bodies are skipped
  balanced, unread. `src/parse/statements.rs` reads a file's statements,
  `src/parse/members.rs` a class's body, `src/parse/signatures.rs` modifiers,
  parameters, return types and property hooks, and `src/parse/model.rs` holds
  what they read.
- `src/print.rs` writes a run of tokens (a type, a default, a value, an
  attribute) as normalized text, so reformatting changes nothing.
- `src/emit.rs` decides what is public and writes the `api/v0` entities:
  `src/emit/classes.rs` a class and which of its members are API (`reachable`),
  `src/emit/members.rs` each member, and `src/emit/text.rs` signatures, contract
  facts and deprecation.
- `src/lib.rs` holds the `Api` the passes build: the manifest and the sources it
  autoloads, read through the Context (so the runner can serve them from Git
  objects, `access: files`), each source's parsed declarations (`Parsed`), the
  files it can't read, reported unresolved, then the entities. `Api::retain`
  keeps the declarations a predicate accepts, by what they declare.

The parsed declarations are public: a `Declaration` is a namespace's `Item` (a
`ClassLike` with its `Member`s, a `Function` or a `NamespaceConstant`), each
with what it `Declared`: its name, line, `Doc` (`@deprecated`, `@internal`,
`@api`, and every tag's name in `tags`, for a team's own) and attributes,
written as `#[Name(arguments)]`. A constructor's promoted parameter is also a
`Property` member of its own (`promoted`), right after the constructor, so
`retain` keeps or leaves it out by its own attributes and tags while the
constructor's signature still lists the parameter.

## Passes

`defaults()` runs these passes over an `Api`, in order:

| Pass                                 | What it does                                                                                                                                                                                                      |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `manifest` (`PASS_MANIFEST`)         | Reads `inputs.root`, `inputs.namespaces`, `composer.json` and the sources its `autoload` names. A revision without `composer.json` is absent, and later passes do nothing; a manifest without an `autoload` fails |
| `parse` (`PASS_PARSE`)               | Reads each source's declarations (`Api::parsed`); a file it can't read is warned of and listed in `metadata.unresolved`                                                                                           |
| `declarations` (`PASS_DECLARATIONS`) | Writes the public declarations of the namespaces read, and the protected members of classes that can be extended, leaving out `@internal` ones                                                                    |

`Passes` puts a pass of a team's own `before` or `after` a named one, `replace`s
one or runs `without` one; a composition naming a pass it lacks fails, listing
the passes it has. `extract(cx, passes)` runs a composition and writes the
extraction, `main(passes)` runs it as an extractor process.

## Extending

A team's conventions are passes between `parse` and `declarations`. They read
each parsed declaration's `Declared` (its doc comment's tags and its attributes)
and leave out, with `Api::retain`, what the team's markers say isn't API. This
one hides what a team marks `#[Experimental]`, a class's members with it:

```rust
use projections_extractor_php_api::{PASS_PARSE, Pass, defaults};

fn main() -> std::process::ExitCode {
    let stable_only = Pass::new("stable-only", |api| {
        api.retain(|declared| {
            !declared.attributes.iter().any(|attribute| {
                attribute.trim_start_matches("#[").trim_start_matches('\\').starts_with("Experimental")
            })
        });
        Ok(())
    });
    projections_extractor_php_api::main(defaults().after(PASS_PARSE, [stable_only]))
}
```

Every other declaration is the built-in's, under the same ID, so a comparison
with the built-in's extraction lines up. `tests/extend.rs` is this extension's
conformance test: it checks what it hides and that the rest is unchanged, and
that a composition naming a pass it lacks fails.

## Tests

`cargo test -p projections-extractor-php-api` runs the lexer's, parser's and
emitter's unit tests (`src/tests.rs`, `src/parse/tests.rs`) and the conformance
test (`tests/extend.rs`). The built-in's own tests, with its fixtures and golden
outputs, are in [`php-public-api`](../php-public-api/README.md#tests).
