# Laravel schema

This extractor applies a Laravel application's migrations, without running PHP
or a database, and maps out the tables a new database would have: columns with
their Blueprint types, primary keys, indexes, unique keys and foreign keys.
Compared across a pull request, it shows what the change's migrations do to your
schema: which tables and columns are added, dropped or renamed, and how types,
defaults, nullability, indexes and relations shift.

<!-- generated: facts -->

- ID: `laravel-schema`
- Extraction schema: [`database/v0`](../../reference/schemas/database.md)
- Drawn by default with: [`database`](../renderers/database.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `database/migrations/*.php`,
  `**/database/migrations/*.php`, `database/schema/*-schema.sql`,
  `**/database/schema/*-schema.sql`

<!-- end generated: facts -->

`projections explore` proposes it for every Laravel application with migrations:
a directory whose `composer.json` requires `laravel/framework`, with
`database/migrations/*.php` or a `database/schema/*-schema.sql` dump. The
Laravel framework's own repository and its packages require `illuminate/*`
components instead, so they aren't proposed.

## When to use it

Use this extractor in any Laravel application to review migrations as an
entity-relationship diagram rather than as a list of Blueprint calls. Every
application commits its migrations, so the schema is already in the repository:
Projections reads it without PHP, Composer, the application's dependencies, its
`.env` or a database, and without `--trust`. It runs in seconds, works safely on
pull requests from forks, and reads any commit in your history, even one whose
dependencies no longer install.

Pair it with [`laravel-routes`](laravel-routes.md) to review your routes
alongside your schema, and [`composer-dependencies`](composer-dependencies.md)
for the packages you depend on.

## What it reads

By default, the extractor finds every Laravel application in the repository,
skipping `vendor/`, `tests/`, fixtures and the like, and reads the migrations in
its `database/migrations` directory in file-name order, as `php artisan migrate`
runs them. Set `application` to read one application, and `paths` to read the
migration directories a service provider's `loadMigrationsFrom` adds.

Each migration's `up()` method is applied to the tables so far:

- `Schema::create`, `Schema::table`, `Schema::drop`, `Schema::dropIfExists`,
  `Schema::rename` and `Schema::dropColumns`, on the default connection or the
  one `Schema::connection(...)` or the migration's `$connection` names.
- Blueprint columns with Laravel's default arguments: `id`, the `increments` and
  integer types (and their `unsigned` forms), `string` and `char` (255
  characters unless given), the text types, `decimal` (8, 2 unless given),
  `float`, `double`, `boolean`, `enum` and `set` with their values, the date and
  time types, `json`, `uuid`, `ulid`, `binary`, `foreignId`, `foreignIdFor`,
  `foreignUuid`, `foreignUlid`, `timestamps`, `softDeletes`, `rememberToken` and
  the `morphs` family with their index.
- Column modifiers: `nullable`, `default`, `useCurrent`, `useCurrentOnUpdate`,
  `unsigned`, `autoIncrement`, `primary`, `unique`, `index`, `fullText`,
  `comment`, `charset`, `collation`, `virtualAs`, `storedAs`, `after`, `first`
  and `change`.
- Foreign keys from `foreignId(...)->constrained()` (referencing the table its
  column names, pluralized, or the one given), `foreignIdFor(Model::class)` and
  `foreign(...)->references(...)->on(...)`, with `onDelete`, `onUpdate`,
  `cascadeOnDelete`, `nullOnDelete` and the like.
- Indexes and keys from `primary`, `unique`, `index`, `fullText`, `spatialIndex`
  and `rawIndex`, named as Laravel names them (`users_email_unique`), and the
  drops and renames: `dropColumn`, `renameColumn`, `dropIndex`, `dropUnique`,
  `dropPrimary`, `dropForeign`, `dropConstrainedForeignId`, `dropTimestamps`,
  `dropSoftDeletes`, `dropMorphs`, `renameIndex`, `drop` and `rename`.
- Conditions on what the schema has, such as
  `if (! Schema::hasColumn('users', 'locale'))`, evaluated against the tables so
  far, and calls to the migration's own methods.

When the application has squashed its migrations with `php artisan schema:dump`,
its `database/schema/<connection>-schema.sql` (mysqldump's, pg_dump's or
SQLite's) is the starting point: its tables, keys and indexes are read with
their SQL types mapped back to Blueprint types, and only the migrations its
`migrations` rows don't list are applied, as `php artisan migrate` does. With
dumps of several connections, the one `config/database.php` makes the default is
read; set `dump` to choose another.

Each table becomes a `table` entity with its `column` entities, whose type is
the Blueprint type with its arguments (`string(255)`, `unsignedBigInteger`,
`decimal(8, 2)`, `enum('open', 'closed')`). Indexes, unique keys, composite
primary keys and foreign keys become `constraint` entities, and each foreign key
links its column to the column it references.

### What it can't see

Rather than guessing, the extractor lists what it can't apply in
`metadata.unresolved`, with its source location and a reason, and says so in its
diagnostics:

- **Raw SQL**, such as `DB::statement(...)` or `DB::unprepared(...)`, and a
  schema dump's triggers, views and other statements.
- **Computed names and arguments**, such as a table name read from `config()`, a
  loop over table names, or a condition on anything but the schema.
- **Methods it doesn't know**, a package's Blueprint macros among them.

Statements that change rows rather than the schema, such as
`DB::table(...)->insert(...)`, are listed in `metadata.skipped`. A table that no
migration read creates (a package's, changed by one of yours) is shown with only
the changes your migrations make, marked `external`.

## Options

<!-- generated: inputs -->

| Input         | Meaning                                                                                                          |
| ------------- | ---------------------------------------------------------------------------------------------------------------- |
| `application` | The Laravel application's directory; otherwise every application whose composer.json requires laravel/framework. |
| `dump`        | The schema dump to start from; default the application's database/schema/<connection>-schema.sql.                |
| `paths`       | More migration directories, as a service provider's loadMigrationsFrom adds them.                                |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`laravel-database`](../../../packages/extractors/laravel-database/README.md)
library. When your migrations use `Blueprint::macro`s of your own, such as
`$table->auditColumns()` for who created and last changed a row, teach the
extractor each one as the PHP a call to it stands for, with the Blueprint as
`$table`. You write this in a small typed program, run as a custom extractor,
without forking the built-in; it keeps every table, column and key the built-in
draws, under the same IDs. See
[Extending](../../../packages/extractors/laravel-schema/README.md#extending).

## What a comparison shows

The [`database`](../renderers/database.md) renderer draws each revision's tables
and their foreign keys.

- **Added or dropped tables and columns**, from a migration that creates or
  drops them. A renamed table or column shows as a removal and an addition.
- **Modified columns**, whose type, arguments, nullability or default changed,
  as a `->change()` migration changes them, with the old and new values.
- **Added or dropped indexes, unique keys and foreign keys**, and changes to a
  key's columns, referenced table or `onDelete` action.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "laravel-schema",
  "id": "laravel-schema",
  "renderer": "database",
  "title": "Laravel schema"
}
```

<!-- end generated: definition -->

## Limitations

- The schema is the one a new database would have after the migrations read, not
  a live database's: changes made outside migrations, and migrations a package
  registers without `paths` naming them, aren't seen.
- Types are Laravel's Blueprint types, not a particular database's SQL types;
  `Schema::defaultStringLength()` set in a service provider isn't read.
- A schema dump's SQL types are mapped back to the Blueprint types that create
  them, so squashing migrations may show small differences where SQL loses the
  distinction (MySQL's `char(36)` for `uuid`, PostgreSQL's integers that have no
  `unsigned`).
- `foreignIdFor()` uses a model's default table and key, not a `$table` or
  `$primaryKey` the model overrides.

## Related

- [`database`](../renderers/database.md) — the renderer that draws the schema.
- [`laravel-routes`](laravel-routes.md) — the routes your application declares.
- [`composer-dependencies`](composer-dependencies.md) — the Composer packages
  your application locks.
- [The default comparator](../comparators/default.md) — determines what changed
  between revisions.

## How it works

See the [package README](../../../packages/extractors/laravel-schema/README.md)
for how migrations are applied and how the extraction is shaped.

## Build your own

Consider writing a custom extractor if the migrations don't capture what you
need:

- **A live database's schema**, by running `php artisan schema:dump` or querying
  `information_schema` with `--trust`. Comparing history then requires a
  database for each revision.
- **Eloquent models and their relations**, read from `app/Models`, as an
  architecture graph of `hasMany`, `belongsTo` and the like.
- **Seed data or lookup tables**, from your seeders.

**In VS Code**, open the Projections view, select **+ New Projection…**, choose
**Write a custom extractor, renderer or comparator** › **Custom extractor**, and
pick a language. You can also choose **Ask an agent to write it** and describe
what you want to see.

**With the CLI**:

```sh
projections init <id> --language node --renderer database
```

An extractor can be any program that prints an extraction. Test your changes as
you go with `projections show -p <id> --trust`.
[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and the
[`database/v0` schema](../../reference/schemas/database.md) documents the fields
the `database` renderer expects.
