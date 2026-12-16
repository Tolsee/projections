# PHP public API

This extractor captures the public API of a PHP library: the namespaces people
use, and the classes, interfaces, traits, enums, functions and constants they
expose, with full signatures. It reads the source statically, with its own
tokenizer and declaration parser, so it needs no PHP and runs nothing from the
repository. Compared across a pull request, it shows what changed for code that
calls, extends or implements the library.

<!-- generated: facts -->

- ID: `php-public-api`
- Extraction schema: [`api/v0`](../../reference/schemas/api.md)
- Drawn by default with: [`api`](../renderers/api.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `composer.json`, `**/composer.json`

<!-- end generated: facts -->

## When to use it

Use this extractor for a Composer package that other code installs, such as a
library published to Packagist, a framework, or an SDK shared within a monorepo,
when you want to review API changes as declarations instead of a source diff. A
parameter becoming required, a return type becoming nullable, a method removed
from a class or added to an interface, a constant's value changing or a method
being deprecated all stand out at a glance.

It needs nothing installed: no PHP, no Composer, no `vendor` directory and no
`--trust`. Applications, such as a Laravel or Symfony site, aren't libraries
that other code calls, so `projections explore` doesn't propose it for them. For
Python use [`python-public-api`](python-public-api.md), for TypeScript use
[`typescript-public-api`](typescript-public-api.md), and for the packages a PHP
project depends on use [`composer-dependencies`](composer-dependencies.md).

## What it reads

The extractor reads `composer.json` from the package's directory (`root`, by
default the repository root) and reads the files its `autoload` section names:

- Every `.php` file under each directory that `psr-4`, `psr-0` and `classmap`
  map, and each file `classmap` names.
- Each file `files` names, which is where a package declares its functions and
  constants (Laravel's `helpers.php`).

It leaves out files that match `exclude-from-classmap`, files under any path
`autoload-dev` names (the package's tests), and files under directories that
ship no code, below a source directory: `vendor`, `tests`, `Tests`, `test`,
`node_modules` and hidden directories.

A revision without `composer.json` (before the package was added) has an absent,
empty API. A `composer.json` without an `autoload` section fails, because there
is nothing to read. A file the parser can't read, such as one with a string that
never closes, is left out and listed in `metadata.unresolved` with its line and
reason, and reported as a warning; the rest of the package is still read.

## What counts as public

PHP has no export list, so the extractor follows the language's visibility and
the PHPDoc tags tools such as Psalm and PHPStan read:

- **Declarations**: every class, interface, trait and enum, every function and
  every namespace constant (`const VERSION = '2.0';`) declared in the files it
  reads. A declaration inside a control block, such as Laravel's
  `if (! function_exists('collect')) { function collect(…) }`, counts as the
  file's own.
- **Members**: public methods, properties and constants; enum cases; and
  protected members of a class that can be extended, because subclasses use
  them. A `final` class's and an enum's protected members can't be reached from
  outside, so they aren't API. Private members never are.
- **`@internal`**: a declaration or member whose doc comment has an `@internal`
  tag isn't public, and an `@internal` class's members aren't either. That is
  how PHP libraries mark code that is public to the language but not part of
  their supported API.
- **Promoted constructor parameters** (`public readonly string $name`) are
  properties as well as parameters.
- **Traits**: a class lists the traits it uses (`use HasMemo;`) on the second
  line of its signature. A trait's members appear once, on the trait.

Each declaration's signature is written as PHP writes it, normalized, so
reformatting the source (line breaks, spacing, a trailing comma) changes
nothing:

- **Classes, interfaces, traits and enums**: their modifiers (`final`,
  `abstract`, `readonly`), `extends`, `implements` and an enum's backing type
  (`enum Kind: string implements HasLabel`).
- **Methods and functions**: modifiers (`final`, `abstract`, visibility,
  `static`), return by reference, every parameter's type (nullable, union,
  intersection and DNF types such as `(Countable&Traversable)|null`), `&` for
  by-reference, `...` for variadic, its default and, for a promoted parameter,
  its modifiers, then the return type. A member without a visibility is written
  `public`.
- **Properties**: modifiers including asymmetric visibility
  (`public private(set)`), `static` and `readonly`, the type and the default,
  and a property's hooks (`{ get; set; }`).
- **Constants and enum cases**: `final`, visibility, the type of a typed
  constant (`const string NAME`), and the value. The value is written whole,
  however long, so a change anywhere in it shows; `contract.value` records it.
- **Attributes** (`#[\SensitiveParameter]`, `#[\Deprecated(…)]`) are recorded in
  `contract.attributes`, each as written. A declaration with a `@deprecated` tag
  or a `#[\Deprecated]` attribute also records why in `data.deprecated`: the
  tag's text, else the attribute's message, else `yes`.

Each declaration is labeled as PHP spells it, by its fully qualified name, with
`()` after a function or method, `$` before a property and `::` between a class
and its member: `Acme\Ledger\Ledger`, `Acme\Ledger\Ledger::post()`,
`Acme\Ledger\Ledger::$name`, `Acme\Ledger\Kind::Credit`,
`Acme\Ledger\open_ledger()`. Its ID is `php:` followed by its label. A
namespace's ID ends in `\` (`php:Acme\Ledger\`), so it never shares an ID with a
class of the same name and is listed just before what it holds, and a namespace
constant's starts with `php:const ` (`php:const Acme\Ledger\VERSION`), since PHP
lets a constant and a class share a name; declarations in the global namespace
(`ledger()`) have no namespace entity. Moving a class to another file without
changing its namespace produces no diff. Evidence points to the declaring file
and line. The extraction declares `metadata.ecosystem: "php"`;
`metadata.package` is the Composer package name, `metadata.sources` the
directories its `autoload` reads and `metadata.files` how many files it read.

## Options

<!-- generated: inputs -->

| Input        | Meaning                                                                                                                 |
| ------------ | ----------------------------------------------------------------------------------------------------------------------- |
| `namespaces` | Namespaces to read (`Acme\\Ledger`), each with the namespaces inside it; default every namespace the package autoloads. |
| `root`       | The package's directory, holding composer.json, relative to the repository; default the root.                           |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`php-api`](../../../packages/extractors/php-api/README.md) library. When your
team marks API its compatibility promise doesn't cover in ways PHP doesn't (an
attribute of its own such as `#[Experimental]`, a doc comment tag the built-in
doesn't read), add the convention as a pass that reads each declaration's doc
comment tags and attributes and leaves out what isn't API. You write this in a
small typed program, run as a custom extractor, without forking the built-in;
every other declaration is the built-in's, under the same ID. See
[Extending](../../../packages/extractors/php-public-api/README.md#extending).

## What a comparison shows

The [`api`](../renderers/api.md) renderer shows every namespace and declaration
with its signature, either side by side or as a unified diff. Added, removed and
modified declarations appear with inline signature diffs, and a member's name is
qualified by its namespace and class. A declaration that becomes deprecated
lists its new `deprecated` reason, in words, among its other changes, and its
new attribute too when its signature is unchanged. The summary bar counts
declarations and changes.

The
[`api-compatibility`](../../../packages/comparators/api-compatibility/README.md)
comparator has no PHP rules yet, so it applies only the rules every ecosystem
shares.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "php-public-api",
  "id": "php-public-api",
  "renderer": "api",
  "title": "PHP public API"
}
```

<!-- end generated: definition -->

## Limitations

- Types are written as the source writes them, short names and all
  (`Collection`, not `\Illuminate\Support\Collection`). A `use` statement
  changed to import another class under the same short name changes no
  signature.
- PHPDoc types (`@param array<string, int>`, `@template`, `@return static`) and
  `@method` and `@property` tags aren't read, only the language's own types.
- Members a class gets from its traits appear on the trait, not on the class,
  and members a class inherits appear on its parent.
- A property with hooks is read-only to callers when it declares hooks without
  `set`. A backed property with only a `get` hook can still be written, which
  this can't tell without reading the hook's body.
- Names created at run time (`class_alias`, `define()`, `eval`) aren't seen.
- Markers your team gives its API (an attribute of its own, a doc comment tag
  other than `@internal`) don't change what is public, unless you add them as a
  convention (see [Extending](#extending-it-with-your-conventions)).
- The parser reads declarations, not every statement. Alternative syntax
  (`if (…): … endif;`) around declarations is read; a file it can't follow is
  reported unresolved rather than read wrongly.

## Related

- [`api`](../renderers/api.md) is the renderer that displays these declarations.
- [`composer-dependencies`](composer-dependencies.md) maps the same package's
  dependencies.
- [`python-public-api`](python-public-api.md),
  [`typescript-public-api`](typescript-public-api.md),
  [`go-public-api`](go-public-api.md), [`rust-public-api`](rust-public-api.md),
  [`swift-public-api`](swift-public-api.md) and
  [`dotnet-public-api`](dotnet-public-api.md) provide the same model for other
  languages.

## How it works

See the [package README](../../../packages/extractors/php-public-api/README.md)
for how the parts fit together.

## Build your own

Consider writing a custom extractor when the declarations a package exposes
aren't the surface you need to review:

- **Another surface**, such as a Laravel application's routes, an Artisan
  command's arguments and options, or a configuration file's keys.
- **Facts the parser doesn't have**, like the generic types PHPDoc or a static
  analyzer infers, or methods a facade forwards with `__callStatic`.

Try the lighter options first: `namespaces` scopes the API to the namespaces you
publish, and `root` points at a package below the repository root. To change the
visual layout, keep this extractor and write a custom renderer.

**With the CLI**, scaffold an extractor while keeping the `api` renderer:

```sh
projections init <id> --language node --renderer api
```

An extractor can be any program that prints an extraction, a PHP script
included. Any extractor that emits `api/v0` declarations with a `data.signature`
works with the `api` renderer. Walk through
[Write your first extractor](../../guides/first-extractor.md) to get started.
