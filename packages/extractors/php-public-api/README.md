---
description: "A Composer package's public API, read statically without running PHP (php-public-api)"
---

# PHP public API — `php-public-api`

The public namespaces and declarations of a Composer package, read statically:
`composer.json`'s `autoload` says which files, and a tokenizer and declaration
parser written in Rust read them without PHP. The user guide is
[its page](../../../docs/builtins/extractors/php-public-api.md).

```json
{
  "extractor": "php-public-api",
  "renderer": "api",
  "inputs": { "root": "packages/billing", "namespaces": ["Acme\\Billing"] }
}
```

<!-- prettier-ignore -->
| Input | Meaning |
|---|---|
| `root` | The package's directory, holding `composer.json`; default the repository root |
| `namespaces` | Namespaces to read (`Acme\\Ledger`), each with the namespaces inside it; default every namespace the package autoloads |

## Parts

`src/lib.rs` is the descriptor and the default composition of the
[`php-api`](../php-api/README.md) library's passes (`manifest`, `parse`,
`declarations`), which reads `composer.json` and the sources it autoloads, reads
each one's declarations without running PHP, and writes the public ones. The
library's README describes each part: `composer.json`'s autoload and whether the
package is a library, which `projections explore` calls through the catalog's
`candidacy`; the lexer; the parser; and what is public.

## Extending

Teams mark API their compatibility promise doesn't cover in ways PHP doesn't: an
attribute of their own (`#[Experimental]`), a doc comment tag the built-in
doesn't read (`@experimental`), a naming convention. The built-in shows all of
it as API. Add the convention as a pass of your own after `parse`, over the
`php-api` library's default composition: each parsed declaration's `Declared`
holds its name, its doc comment's tags and its attributes, and `Api::retain`
leaves out the ones your markers say aren't API, with a class's members going
with it. The extension is a custom extractor: a small Rust program that runs the
library's `main` with the default composition and your pass. Every other
declaration is the built-in's, under the same ID:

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

```json
{
  "id": "api",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/api/Cargo.toml"],
    "sources": ["tools/api"]
  },
  "renderer": "api"
}
```

The [`php-api` README](../php-api/README.md) describes the core (the `Api`, the
parsed declarations and `retain`), the passes, and the example its extension
conformance test runs.

## Contract facts

Each declaration carries `data.contract`, its
[language-neutral contract facts](../../../docs/reference/schemas/api.md#contract):
its `declaration` and PHP's `term` (`namespace`, `class`, `interface`, `trait`,
`enum`, `case`, `method`, `property`, `class constant`, `constant`, `function`),
`signatures` (each parameter's type, default, `variadic` and `passing: ref` for
`&`), `static`, `abstract` (abstract classes and methods, and every interface
method), `sealed` (`final` classes, methods and constants, and enums),
`readonly` (readonly properties, a readonly class's properties, constants and
cases), a property's `access` (`private(set)` and readonly leave out `write`),
`type`, `value`, an enum's `underlying` backing type, `supertypes` from
`extends` and `implements`, and `attributes`, each PHP attribute as written
(`#[\Deprecated('Use post() instead', since: '2.0')]`). PHP's own facts are in
`native`: `traits` (the traits a class uses), `readonly` (a readonly class),
`promoted` (a property promoted from a constructor parameter) and `api` (a
PHPDoc `@api` tag). A deprecated declaration (`@deprecated` or `#[\Deprecated]`)
also has `data.deprecated`, why in words (the tag's text, else the attribute's
message, else `yes`), which the api renderer draws in its UI font rather than as
code.

## Tests

`tests/fixtures/ledgerkit/{v1,v2}` is a PSR-4 library two releases apart, with
`autoload.files` helpers in braced namespaces and a `function_exists` guard, an
`@api` class using a trait, promoted constructor properties, a final readonly
class, a backed enum, interfaces, an abstract class, an `@internal` class and
method, private members, a typed constant, asymmetric visibility, a DNF type, a
long constant value and an `autoload-dev` test suite. v2 makes breaking changes
(a required parameter, a nullable return, a removed method, an interface method)
and compatible ones (an optional parameter, a method, an enum case, a class, a
deprecation). `tests/fixtures/broken` has a file that can't be read. The api
renderer's PHP scenario
(`packages/renderers/api/fixtures/php-{before,after}.json`) is `ledgerkit`'s
extraction; the library's unit tests compare it. `tests/output.rs` pins the
extraction, or the failure, for every fixture and input, byte for byte, in
`tests/fixtures/goldens`. Regenerate them with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-php-public-api`.
