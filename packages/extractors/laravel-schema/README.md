---
description: The tables a Laravel application's migrations build (database/v0)
---

# Laravel schema — `database/v0`

`laravel-schema` describes the tables a new database would have after a Laravel
application's migrations: one `table` entity per table with its `column`
entities, and a `constraint` entity per index, unique key, composite primary key
and foreign key, linked as the [`database`](../../renderers/database/README.md)
renderer draws them.

```json
{
  "id": "schema",
  "extractor": "laravel-schema",
  "inputs": {"application": "apps/helpdesk", "paths": ["modules/billing/migrations"]}
}
```

- `inputs.application`: the application's directory.
- `inputs.paths`: more migration directories, as a service provider's
  `loadMigrationsFrom` adds them; their migrations run in file-name order with
  the application's.
- `inputs.dump`: the schema dump to start from, of one application: with
  several, select it with `inputs.application`.
- Without `application`, every Laravel application in the repository: each
  directory whose `composer.json` requires `laravel/framework`, with
  `database/migrations/*_*.php` or a `database/schema/*-schema.sql` dump,
  outside `vendor/`, test and fixture directories.

## How migrations are applied

Projections applies the migrations itself, with
[`php-support`](../php-support/README.md)'s reader: no PHP, Composer, `vendor/`
or database, and no trust, so it is quick and works on every revision.

- Migrations run in file-name order, as `php artisan migrate` runs them. Each
  file's migration class (an anonymous `return new class extends Migration` or a
  named one) has its `up()` applied; its `$connection` and properties with
  literal values are read, and calls to its own methods followed.
- **Schema builder**: `Schema::create`, `table`, `drop`, `dropIfExists`,
  `rename` and `dropColumns`, on `Schema::connection(...)`'s connection when it
  names one; `withoutForeignKeyConstraints` runs its callback, and
  `defaultStringLength` sets `string`'s default length.
- **Conditions**: `Schema::hasTable`, `hasColumn`, `hasColumns` and `hasIndex`
  (by name or columns, and of the type its third argument names) are evaluated
  against the tables so far, with `!`, `&&` and `||`, and with arguments by
  position or name. In a Blueprint callback they ask of the table as it was
  before the callback, as Laravel runs the callback before changing the table. A
  `return` ends the `up()` or callback it is in, however deeply nested.
- **Blueprint**: Laravel 11's column methods with their default arguments and
  column names (`id`, `timestamps`, `softDeletes`, `rememberToken`, `morphs`,
  `uuid`, `ulid`, `foreignId` and the rest), column modifiers (`nullable`,
  `default`, `useCurrent`, `unsigned`, `autoIncrement`, `primary`, `unique`,
  `index`, `comment`, `after`, `first`, `change`, ...), foreign keys
  (`constrained`, `foreignIdFor`, `foreign()->references()->on()` and their
  actions), index commands named as `Blueprint::createIndexName` names them, and
  the drops and renames of columns, indexes, keys and the table (keys to a
  renamed table or column follow it). A `->change()` replaces the column's
  definition, as Laravel 11 does.
- **Schema dumps**: `database/schema/<connection>-schema.sql` (the default
  connection's, as `config/database.php` names it, when there are several) is
  read first: `CREATE TABLE` with its columns, keys and indexes, `CREATE INDEX`,
  `ALTER TABLE ... ADD`, and pg_dump's sequences that make a column
  auto-increment, with SQL types mapped to Blueprint types. MySQL's index on
  each foreign key is left out, as Laravel creates none. The rows its
  `INSERT INTO migrations` or `COPY ... migrations` add are the migrations it
  holds, which aren't applied again. Its tables are those of PostgreSQL's
  `public` schema (or the one schema they're all in); another schema's, and
  `CHECK` and other constraints it doesn't read, are listed as unresolved.

## What it can't see

Everything not applied is listed, never dropped silently:

- `metadata.unresolved`: raw SQL (`DB::statement`), a dump's statements other
  than tables, keys and indexes, computed names and arguments, conditions on
  anything but the schema, loops, and methods and modifiers it doesn't know,
  each with its `source`, `line`, `text` and `reason`; each is a diagnostic too.
- `metadata.skipped`: statements that change rows, not the schema
  (`DB::table(...)->insert(...)`).
- A table no migration read creates is shown with only the changes read, its
  data `external: true`.

## What the extraction contains

- `table`: `table:users`, `table:apps/helpdesk/users` for an application in
  `apps/helpdesk`, `table:@analytics/events` on the `analytics` connection.
  Data: `database` (the connection, or null), `application`, `external`, and the
  table's `comment`, `engine`, `charset` and `collation` when set.
- `column`: `column:users/email`. Data: `table`, `type` (the Blueprint type with
  its arguments, `unsigned` integers named as their `unsigned*` methods:
  `string(255)`, `unsignedBigInteger`, `decimal(8, 2)`), `blueprintType`,
  `nullable`, `primaryKey`, `autoIncrement`, `unsigned`, `hasDefault`, `default`
  (`defaultExpression` when it is SQL, such as `CURRENT_TIMESTAMP`) and
  modifiers such as `comment`, `onUpdate` and `virtualAs`.
- `constraint`: `constraint:users/unique/users_email_unique`,
  `constraint:posts/foreign-key/posts_user_id_foreign`, and
  `constraint:tag_ticket/primary-key/primary` for a composite primary key (a
  one-column key is its column's `primaryKey`). Data: `table`, `type`
  (`primary-key`, `unique`, `index`, `fulltext`, `spatial` or `foreign-key`),
  `columns`, `databaseName`, and a foreign key's `target`, `references`,
  `onDelete` and `onUpdate`.
- Relationships: `contains` (table to column and constraint), `constrains`
  (constraint to column), `references` (foreign key to table) and `foreign-key`
  (column to the column it references).
- `metadata`: `framework` (`laravel`), `authority`, `applications` (each one's
  `path`, `dump` and its `migrations`, each `applied` or held by the dump),
  `unresolved`, `skipped` and `limitations`.

## Extending

A `Blueprint::macro` of your own, such as `$table->auditColumns()` for who
created and last changed a row or `$table->money('total')` for an amount in your
precision, is listed as unresolved, and its columns are missing: only running
the application would define it. Teach the reader the macro instead, as the PHP
a call to it stands for with the Blueprint as `$table`, defined by a pass of
your own before `apply`. The extension is a custom extractor: a small Rust
program that runs the library's `main` with the default composition and your
pass. It draws every table, column and key the built-in draws, under the same
IDs, plus what your macros add, at the call's line:

```rust
use projections_extractor_laravel_database::{Macro, PASS_APPLY, Pass, defaults};

fn main() -> std::process::ExitCode {
    let macros = Pass::new("macros", |schema| {
        // `$table->money('total')` is a decimal in the team's precision, never negative.
        schema.macros.define(
            "money",
            Macro::new(|call| match call.text(0, "name") {
                Some(name) => Ok(format!("$table->decimal('{name}', 12, 2)->unsigned();")),
                None => Err("money takes the column's name".into()),
            }),
        );
        Ok(())
    });
    projections_extractor_laravel_database::main(defaults().before(PASS_APPLY, [macros]))
}
```

```json
{
  "id": "schema",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/schema/Cargo.toml"],
    "sources": ["tools/schema"]
  },
  "renderer": "database"
}
```

The [`laravel-database` README](../laravel-database/README.md) describes the
core (`apply`, the `State` and `Table`, `Macros` and what a macro is given), the
passes, and the complete example its extension conformance test runs.

## Tests

```sh
npm run tools -- test projections-extractor-laravel-schema
```

`tests/fixtures/helpdesk` is a synthetic Laravel 11 helpdesk's migrations at two
revisions, and `tests/fixtures/squashed` an application whose early migrations
were squashed into a MySQL schema dump. The `database` renderer's
`laravel-helpdesk` scenario fixtures are the helpdesk's extractions; regenerate
them with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-laravel-schema`.
`tests/output.rs` pins the extraction (or failure) and diagnostics for each
fixture and input in `tests/fixtures/goldens`, byte for byte.
