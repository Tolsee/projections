---
description: "The core of laravel-routes, public so a team composes its own routing conventions on top"
---

# Laravel routing

`projections-extractor-laravel-routing` is the core of the
[`laravel-routes`](../laravel-routes/README.md) built-in, public so a team can
encode its own routing conventions on top of it rather than fork it. The
built-in is this crate's default composition:

```rust
projections_extractor_laravel_routing::extract(cx, projections_extractor_laravel_routing::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_laravel_routing::main(defaults().before(PASS_READ, [macros()]))
}
```

It reads PHP with [`php-support`](../php-support/README.md)'s reader (whose
`Literal`, `Macro`, `MacroCall` and `Macros` it re-exports) and uses the
[Rust extractor SDK](../sdk/README.md). Add it from this repository at the
release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-laravel-routing = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `read_application(root, files, read, macros)` reads one application: its
  routing registration (`bootstrap/app.php`'s `withRouting`, or a
  `RouteServiceProvider`), then each route file evaluated as Laravel's router
  evaluates it. The `Application` it returns has its `routes`, `middleware`
  (groups, aliases and settings), `unresolved` declarations and each route
  `files` read, with whether the registration reached it.
- A `Route` is one route as `php artisan route:list` prints it: `verbs`, `path`,
  `action`, `name`, `middleware`, `without_middleware`, `wheres`, `domain`,
  `options`, `conditions` and its `source` and `line`. `signature(route)` writes
  its one-line summary, and `entities(app, routes, middleware, unresolved)`
  draws an application's as `api/v0` entities.
- `Resource` and `expand(resource, group)` are `Route::resource`'s expansion:
  each action's route, as Laravel's `ResourceRegistrar` names it.
- `Macros` are the team's `Route::macro`s, by exact name. A `Route::` method
  Laravel doesn't have is looked up there; a `Macro` returns the PHP a call to
  it stands for (`Route::get('/up', HealthController::class);`), given the
  call's `MacroCall`: its `name`, and each argument's PHP source (`arguments`),
  name when passed by name (`names`) and literal value (`literals`).
  `argument(index, name)` and `text(index, name)` bind a parameter as PHP does,
  by name or else by position. That PHP is read in the call's group, with the
  attributes chained before it, and what it declares is at the call's line. A
  macro that returns an error, PHP the reader can't parse, a call that spreads
  its arguments, or a call chained after a macro is listed as unresolved, with
  why.

## Passes

A `Pass` is a named step over the `Routing` passes share: the extractor's
context (`cx`), the team's `macros`, each application's directory (`roots`), the
`applications` read, the `entities` and more `metadata`. `defaults()` is, in
order:

| Pass           | What it does                                                                                                 |
| -------------- | ------------------------------------------------------------------------------------------------------------ |
| `applications` | Finds the applications with route files (`inputs.application`, else each one requiring `laravel/framework`). |
| `read`         | Reads each application's registration and route files with `Routing::macros`.                                |
| `entities`     | Draws each application's routes, middleware and unresolved declarations.                                     |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Define macros before `read`; change the routes read after `read`; change or add
to entities after `entities`. Items an extension adds use an ID prefix of its
own, never the built-in's (`route:`, `middleware:`, `unresolved:`).

## Extending

A team's `Route::macro`s are macros of its own. This pass teaches the reader
two: `Route::healthCheck()` is the health route every service has, and
`Route::tenantResource($name, $controller)` an API resource under the tenant's
prefix, through its middleware. A second pass leaves out the team's `/_debug`
tooling routes. Without them both macro calls are unresolved and the debug
routes are listed:

```rust
use projections_extractor_laravel_routing::{Macro, PASS_READ, Pass, defaults};

fn macros() -> Pass {
    Pass::new("macros", |routing| {
        routing.macros.define(
            "healthCheck",
            Macro::new(|_| Ok("Route::get('/up', \\App\\Http\\Controllers\\HealthController::class)->name('health');".into())),
        );
        routing.macros.define(
            "tenantResource",
            Macro::new(|call| match (call.argument(0, "name"), call.argument(1, "controller")) {
                (Some(name), Some(controller)) => Ok(format!(
                    "Route::prefix('t/{{tenant}}')->middleware('tenant')->apiResource({name}, {controller})->only(['index', 'show']);"
                )),
                _ => Err("tenantResource takes a name and a controller".into()),
            }),
        );
        Ok(())
    })
}

fn without_debug() -> Pass {
    Pass::new("without-debug", |routing| {
        for application in &mut routing.applications {
            application.routes.retain(|route| !route.path.starts_with("/_debug/"));
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    let passes = defaults().before(PASS_READ, [macros()]).after(PASS_READ, [without_debug()]);
    projections_extractor_laravel_routing::main(passes)
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that every route
the built-in draws is there, unchanged, beside the macros' routes.

## Tests

```sh
cargo test -p projections-extractor-laravel-routing
```

The built-in's output, pinned on its fixtures, and its route tables are
[`laravel-routes`](../laravel-routes/README.md#tests)' tests.
