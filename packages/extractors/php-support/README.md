---
description: "Shared support for the PHP extractors: a reader for PHP source and Laravel application discovery"
---

# PHP support

`projections-extractor-php-support` is shared by
[`laravel-database`](../laravel-database/README.md) and
[`laravel-routing`](../laravel-routing/README.md), the libraries the
[`laravel-schema`](../laravel-schema/README.md) and
[`laravel-routes`](../laravel-routes/README.md) built-ins are composed from; it
registers no extractor itself. It reads the PHP that Laravel's route files,
migrations, service providers and a library's classes are written in without
running PHP, so extraction needs no PHP, Composer, `vendor/` directory or
database and works on any revision, however old its dependencies.

```rust
let statements = projections_extractor_php_support::parse(source, "routes/web.php")?;
```

## The reader

- `lex` turns source into tokens: names (qualified ones whole), variables,
  numbers, strings (single- and double-quoted, heredocs, nowdocs and backticks,
  their contents decoded), doc comments, attribute openers and punctuation.
  Other comments are dropped, and text outside `<?php ... ?>` is skipped.
- `parse` turns tokens into statements (namespaces, `use` imports, classes,
  interfaces, traits and enums with their members, functions, `if`, loops,
  `try`, `return`) and expressions with PHP's operator precedence: literals,
  arrays, variables, names, function, method and static calls with named and
  spread arguments, `new` and anonymous classes, closures and arrow functions,
  property and constant access, and unary, binary, ternary and assignment
  operators. A statement it can't read becomes `StmtKind::Unparsed`, with why,
  rather than failing the file; only source the lexer can't read (an
  unterminated string, comment or heredoc) is an error, naming the file and
  line.
- `chain` flattens a fluent call
  (`Route::middleware('auth')->prefix('admin') ->group(...)`,
  `$table->string('email')->unique()`) into its root and its calls, first to
  last, and `bind` binds a call's positional and named arguments to a method's
  parameters as PHP does.
- `Scope::literal` evaluates the expressions written as data: strings
  (interpolating the variables it knows), numbers, `true`, `false`, `null`,
  arrays, `Foo::class` resolved through the file's namespace and imports
  (`Names`), `__DIR__`, `.` concatenation and a negated number. Anything else
  has no literal value, and the caller says so rather than guessing.

Nothing is run or included. Each node keeps its line and byte span, so each
reader can quote what it didn't interpret.

## Laravel

`laravel::applications` finds a repository's Laravel applications: each
directory whose `composer.json` requires `laravel/framework` and that has
`artisan`, route files or migrations, outside `vendor/`, test, fixture and build
directories. The framework's own repository and its packages require
`illuminate/*` components instead, so they aren't applications.
`laravel::plural`, `singular`, `snake`, `model_table` and `model_foreign_key`
name things as Laravel's `Str` helpers and Eloquent's defaults do.

## Macros

`Macros` are the methods a team adds to Laravel's router or Blueprint with
`Route::macro` or `Blueprint::macro`, which only running the application would
define. Each `Macro`, by exact name, returns the PHP statements a call stands
for, given its `MacroCall`: the method's `name`, and each argument's PHP source
(`arguments`), name when passed by name (`names`) and literal value
(`literals`), with `argument(index, name)` and `text(index, name)` binding a
parameter as PHP does; or an error the reader lists as the call's unresolved
reason. A call that spreads its arguments is listed as unresolved. A reader
looks a method up there only when Laravel has no method of that name, so without
macros it reads as before.

## Tests

```sh
npm run tools -- test projections-extractor-php-support
```
