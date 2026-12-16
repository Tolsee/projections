# Laravel routes

This extractor reads a Laravel application's route files directly and lists
every route they declare: its HTTP verbs, path, controller action, name and the
middleware it goes through, as `php artisan route:list` would print them. When
you compare two revisions in a pull request, it answers a simple question: which
URLs does this change add, remove, send somewhere else, or put behind different
middleware?

<!-- generated: facts -->

- ID: `laravel-routes`
- Extraction schema: [`api/v0`](../../reference/schemas/api.md)
- Drawn by default with: [`api`](../renderers/api.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `routes/*.php`, `**/routes/*.php`

<!-- end generated: facts -->

## When to use it

Use this extractor in any Laravel application when you want to review routing
changes as the routes they produce rather than reading diffs of route files. A
resource gaining an action, a group moving under a new prefix, a route losing
its `auth` middleware, a controller method being renamed or a middleware group
gaining a member all show up as concrete changes.

Because Projections evaluates the route files itself, the way Laravel's router
does, it needs no PHP, no Composer, no `vendor/` directory, no database and no
`--trust`. It runs quickly on any revision in your history, even old commits
whose dependencies you no longer have.

It only sees what the application's own route files declare, not routes a
package registers (see [what it can't see](#what-it-cant-see)). Pair it with
[`laravel-schema`](laravel-schema.md) to review your database alongside your
routes, and [`composer-dependencies`](composer-dependencies.md) for the packages
you depend on.

## What it reads

By default, the extractor finds every Laravel application in the repository: a
directory whose `composer.json` requires `laravel/framework` and that has
`artisan`, route files or migrations, skipping `vendor/`, `tests/`, fixtures and
the like. The Laravel framework's own repository and its packages require
`illuminate/*` components instead, so they aren't read. Set `application` to
read one application. Each route's ID includes its application's directory, so
several applications can be listed together.

It starts where Laravel does, with the application's routing registration:

- **Laravel 11 and later**: `withRouting(...)` in `bootstrap/app.php`. The `web`
  files are read in the `web` middleware group, the `api` files in the `api`
  group under `apiPrefix` (`api` by default), `health` adds its health check
  route, and the `then` callback's groups are read as written. A `using`
  callback replaces all of them.
- **Older applications**: the `boot()` and `map()` methods of
  `app/Providers/RouteServiceProvider.php`, with its `$namespace` qualifying
  string actions.
- **Neither**: Laravel's defaults, `routes/web.php` in the `web` group and
  `routes/api.php` under `api`.

Any other file directly in `routes/` (but `console.php` and `channels.php`,
which declare commands and broadcast channels) is read without a group's
attributes, and the extraction says it isn't registered. A file a route file
`require`s, or a group loads with `->group(base_path('routes/admin.php'))`, is
read in the group it's loaded in.

It evaluates the route files the way Laravel's router does:

- `Route::get`, `post`, `put`, `patch`, `delete`, `options`, `any` and `match`
  (a `GET` route also answers `HEAD`), `Route::view`, `Route::redirect`,
  `Route::permanentRedirect` and `Route::fallback`.
- Actions written as `[TicketController::class, 'show']`,
  `'TicketController@show'`, an invokable `TicketController::class`, a method
  name in a `Route::controller(...)` group, or a closure.
- Groups in all their forms, chained
  (`Route::prefix('admin')->name('admin.') ->middleware('auth')->group(...)`) or
  as `Route::group([...], ...)`, with `prefix`, `name` (`as`), `middleware`,
  `withoutMiddleware`, `controller`, `namespace`, `domain`, `where` and
  `scopeBindings` nested as Laravel nests them.
- A route's own `->name()`, `->middleware()`, `->withoutMiddleware()`,
  `->where()` and the `whereNumber`, `whereAlpha`, `whereAlphaNumeric`,
  `whereUuid`, `whereUlid` and `whereIn` helpers, `->domain()`, `->can()` (the
  `can:` middleware), `->defaults()`, `->withTrashed()` and the like, and
  `Route::pattern()`'s global constraints.
- `Route::resource` and `apiResource` expanded to their actions with `only`,
  `except`, `names`, `name`, `parameters`, `scoped`, `shallow`, `middleware` and
  `middlewareFor`, nested resources (`tickets.comments`) and prefixed ones
  (`admin/teams`); `Route::singleton` and `apiSingleton` with `creatable` and
  `destroyable`; and `Route::resources` and `apiResources`.
- A `foreach` over a literal list, expanded once per value.

Each route becomes a `route` entity labeled with its verbs and path
(`GET|HEAD /tickets/{ticket}`). Its signature shows its action, then its name,
middleware, constraints, domain, other settings and conditions, such as
`App\Http\Controllers\TicketController@show as tickets.show middleware [web, auth, verified]`.

The middleware the application configures is listed too, as `middleware`
entities: each group, alias and setting that `bootstrap/app.php`'s
`withMiddleware` callback declares or changes
(`web  append App\Http\Middleware\HandleInertiaRequests`), or that an older
application's `app/Http/Kernel.php` declares in `$middleware`,
`$middlewareGroups` and `$middlewareAliases`. Routes name the groups they go
through rather than repeating their members, so adding a member to a group
modifies the group, not every route in it.

### What it can't see

Some routes only exist once the application boots. Rather than guessing, the
extractor lists them as `unresolved` entities with their source location and a
reason:

- **Packages' routes**, such as `Auth::routes()`, Fortify's or Folio's pages, or
  a package's own route macro (`Route::feeds()`). The call itself is recorded,
  but the routes it adds aren't expanded.
- **Routes built from computed values**, such as a path or middleware read from
  `config()`. A `foreach` over a literal list is expanded.
- **Route files a package's service provider loads**, which the application's
  registration doesn't name.

Conditions (`if (app()->environment('local'))`) aren't evaluated. Their routes
are still listed, with the condition as written in the signature.

## Options

<!-- generated: inputs -->

| Input         | Meaning                                                                                                          |
| ------------- | ---------------------------------------------------------------------------------------------------------------- |
| `application` | The Laravel application's directory; otherwise every application whose composer.json requires laravel/framework. |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`laravel-routing`](../../../packages/extractors/laravel-routing/README.md)
library. When your routes use `Route::macro`s of your own, such as
`Route::healthCheck()` for a route every service has, teach the extractor each
one as the PHP a call to it stands for; it is read in the call's group. You
write this in a small typed program, run as a custom extractor, without forking
the built-in; it keeps every route the built-in draws, under the same IDs. See
[Extending](../../../packages/extractors/laravel-routes/README.md#extending).

## What a comparison shows

The [`api`](../renderers/api.md) renderer sorts routes by path so all routes for
a resource stay grouped together.

- **Added or removed routes**, such as a resource's new action, a new API
  version's routes, or a route moved to a new path. Because a route's identity
  is its verbs and path, changing either one shows up as a removal and an
  addition.
- **Modified routes**, where the same verbs and path now reach a different
  controller or action, gain or lose a name, go through different middleware (an
  `auth` or `can:` added or removed, a group's middleware changing), or gain a
  constraint or condition. Changed portions of the signature are struck through
  and underlined in place.
- **Modified middleware**, where a group gains or loses a member, an alias
  points at another class, or a setting such as `validateCsrfTokens(except:)`
  changes.
- **Added or removed unresolved declarations**, so a new `Auth::routes()` call
  is still visible even though its routes aren't expanded.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "laravel-routes",
  "id": "laravel-routes",
  "renderer": "api",
  "title": "Laravel routes"
}
```

<!-- end generated: definition -->

## Limitations

- Routes are ordered by path rather than Laravel's matching order, so a change
  that only reorders two overlapping routes won't show up as a diff.
- Middleware is listed as the route files and registration declare it (group
  names such as `web`, aliases such as `auth`, classes), not expanded into the
  members of Laravel's default `web` and `api` groups.
- `Route::resourceVerbs`, route model bindings and service providers other than
  `RouteServiceProvider` aren't read.
- The `api` renderer displays up to 500 routes (putting changed routes first in
  a comparison); the host's table view shows all of them.

## Related

- [`api`](../renderers/api.md) — the renderer that displays the route table.
- [`laravel-schema`](laravel-schema.md) — the tables your migrations build.
- [`composer-dependencies`](composer-dependencies.md) — the Composer packages
  your application locks.
- [The default comparator](../comparators/default.md) — determines what changed
  between revisions.

## How it works

See the [package README](../../../packages/extractors/laravel-routes/README.md)
for how the route files are evaluated and how the extraction is shaped.

## Build your own

Consider writing a custom extractor if the route files don't capture what you
need:

- **The booted route table**, including packages' routes, by running
  `php artisan route:list --json` with `--trust`. Comparing history then
  requires an environment that installs each revision's dependencies.
- **Routes grouped by what protects them**, as an architecture graph of
  middleware groups, policies and the routes behind each.
- **Route callers**, matching `route('tickets.show')` calls in Blade views and
  controllers to the routes they name.

**In VS Code**, open the Projections view, select **+ New Projection…**, choose
**Write a custom extractor, renderer or comparator** › **Custom extractor**, and
pick a language. You can also choose **Ask an agent to write it** and describe
what you want to see.

**With the CLI**:

```sh
projections init <id> --language node --renderer api
```

An extractor can be any program that prints an extraction. Test your changes as
you go with `projections show -p <id> --trust`.
[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example, and the [`api/v0` schema](../../reference/schemas/api.md)
documents the fields the `api` renderer expects.
