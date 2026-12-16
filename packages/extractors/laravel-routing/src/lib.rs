//! The core of the `laravel-routes` built-in, public so a team composes its own routing conventions on top of it
//! rather than fork it: the route table a Laravel application's route files declare, read without PHP, Composer or
//! booting the application, as `api/v0`.
//!
//! The application's routing registration (`withRouting` in Laravel 11's `bootstrap/app.php`, or an older
//! application's `RouteServiceProvider`) says which files in `routes/` are read, under which middleware group and
//! prefix. Each file is evaluated as Laravel's router evaluates it, so `Route::get` and the other verbs, groups with
//! their prefixes, names, middleware, controllers, domains and constraints, and `Route::resource`, `apiResource` and
//! `singleton` (with `only`, `except`, `names`, `parameters`, nesting and `shallow`) expand to the routes
//! `php artisan route:list` prints, each with the middleware it goes through. The middleware groups, aliases and
//! settings the application configures are listed too. Anything that needs the running application is listed as
//! unresolved rather than guessed.
//!
//! The built-in is [`defaults`], a composition of named passes over a [`Routing`]: [`PASS_APPLICATIONS`] finds the
//! applications, [`PASS_READ`] reads each one's routes with the team's [`Macros`] and [`PASS_ENTITIES`] draws them.
//! A team's `Route::macro`s are macros of its own ([`Macros::define`]), each the PHP a call to it stands for, defined
//! by a pass before [`PASS_READ`]; a pass after it can change the routes read. [`main`] runs a composition as an
//! extractor.
//!
//! ```no_run
//! use projections_extractor_laravel_routing::{Macro, PASS_READ, Pass, defaults};
//!
//! fn main() -> std::process::ExitCode {
//!     // `Route::healthCheck()` is the team's macro for the route every service has.
//!     let macros = Pass::new("macros", |routing| {
//!         routing.macros.define(
//!             "healthCheck",
//!             Macro::new(|_| Ok("Route::get('/up', \\App\\Http\\Controllers\\HealthController::class)->name('health');".into())),
//!         );
//!         Ok(())
//!     });
//!     projections_extractor_laravel_routing::main(defaults().before(PASS_READ, [macros]))
//! }
//! ```

mod bootstrap;
mod build;
mod middleware;
mod passes;
mod resources;
mod route;
mod router;

pub use build::{entities, signature};
pub use passes::{PASS_APPLICATIONS, PASS_ENTITIES, PASS_READ, Pass, Passes, defaults};
pub use projections_extractor_php_support::{Literal, Macro, MacroCall, Macros};
pub use resources::{Names as ResourceNames, Resource, expand};
pub use route::{Action, Group, Middleware, Route, Unresolved};

use anyhow::Result;
use projections_extractor_php_support::laravel;
use projections_extractor_sdk::{Context, text};
use serde_json::{Map, Value, json};
use std::process::ExitCode;

/// The built-in's extractor ID.
pub const EXTRACTOR: &str = "laravel-routes";

/// What the extraction says it doesn't show, in its metadata.
pub const LIMITATIONS: [&str; 5] = [
    "The routes the application's route files declare, read statically: routes a package registers (Auth::routes(), Fortify, Folio pages, broadcasting) and routes built from computed values are listed as unresolved, not expanded; a foreach over a literal list is expanded.",
    "The route files read are those bootstrap/app.php's withRouting or a RouteServiceProvider registers, under their middleware group and prefix (Laravel's web and api defaults when neither is found); other files in routes/ (but console.php and channels.php) are read without a group's attributes and listed in metadata.applications as unregistered.",
    "Conditions such as `if (app()->environment('local'))` are recorded as written, not evaluated: a route under one is listed with it.",
    "Middleware is listed as declared (group names, aliases and classes), not expanded into the members of Laravel's default web and api groups; the changes bootstrap/app.php's withMiddleware or app/Http/Kernel.php makes to them are their own entities.",
    "Routes are listed by path, not in the order Laravel matches them; Route::resourceVerbs, model bindings and implicit enum bindings aren't read.",
];

/// What reading one application found.
pub struct Application {
    /// Its directory: `""` or ending in `/`.
    pub root: String,
    /// Where it registers its routes.
    pub registration: &'static str,
    pub routes: Vec<Route>,
    pub middleware: Vec<Middleware>,
    pub unresolved: Vec<Unresolved>,
    /// Each route file read, and whether the registration reached it.
    pub files: Vec<(String, bool)>,
}

/// Reads the application at `root` among `files` (repository-relative and sorted); `read` gives a file's contents. A
/// `Route::` method Laravel doesn't have is read as what its macro among `macros` expands to.
pub fn read_application(root: &str, files: &[String], read: &dyn Fn(&str) -> Option<String>, macros: &Macros) -> Application {
    let mut router = router::Router::new(root, read, macros);
    let registration = bootstrap::register(&mut router, files);
    let mut read = router.finish();
    read.routes = registered_last(read.routes, &read.files);
    read.routes.sort_by(|a, b| (&a.path, &a.verbs).cmp(&(&b.path, &b.verbs)));
    Application {
        root: root.to_owned(),
        registration,
        routes: read.routes,
        middleware: read.middleware.0,
        unresolved: read.unresolved,
        files: read.files,
    }
}

/// `routes` (in the order they were registered) as Laravel's route collection keeps them: a route registered again with
/// the same verbs, domain and path replaces the earlier one. Only unconditional routes from registered files replace
/// each other; a route under a condition, or in a file the registration doesn't reach, is an alternative of its own.
fn registered_last(routes: Vec<Route>, files: &[(String, bool)]) -> Vec<Route> {
    let replaceable =
        |route: &Route| route.conditions.is_empty() && files.iter().any(|(file, registered)| *registered && *file == route.source);
    let mut last = std::collections::HashMap::new();
    for (index, route) in routes.iter().enumerate().filter(|(_, route)| replaceable(route)) {
        last.insert((&route.verbs, &route.domain, &route.path), index);
    }
    let kept: Vec<bool> = routes
        .iter()
        .enumerate()
        .map(|(index, route)| !replaceable(route) || last[&(&route.verbs, &route.domain, &route.path)] == index)
        .collect();
    routes
        .into_iter()
        .zip(kept)
        .filter_map(|(route, kept)| kept.then_some(route))
        .collect()
}

/// Route files, under an application's directory.
const ROUTE_FILES: &str = "routes/*.php";
/// The files that register an application's routes (Laravel 11's and an older application's), under its directory.
const REGISTRATIONS: [&str; 2] = ["bootstrap/app.php", "app/Providers/RouteServiceProvider.php"];

/// Whether an application has routes to read: route files, or a registration that may load them from elsewhere
/// (`withRouting(using: ...)`, a provider's `loadRoutesFrom`).
fn has_routes(files: &[String], root: &str) -> bool {
    files.iter().any(|file| {
        file.strip_prefix(root).is_some_and(|rest| {
            REGISTRATIONS.contains(&rest)
                || rest
                    .strip_prefix("routes/")
                    .is_some_and(|name| !name.contains('/') && name.ends_with(".php"))
        })
    })
}

/// What passes share: the revision they read, the team's macros, the applications found and read, and the entities and
/// metadata they draw.
pub struct Routing<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The team's `Route::macro`s, by name: none until a pass defines them.
    pub macros: Macros,
    /// Each application's directory (`""` or ending in `/`) with route files, by [`PASS_APPLICATIONS`].
    pub roots: Vec<String>,
    /// Each application's routes, middleware and unresolved declarations, by [`PASS_READ`].
    pub applications: Vec<Application>,
    /// The extraction's entities, by [`PASS_ENTITIES`].
    pub entities: Vec<Value>,
    /// More metadata of the extraction, beside its framework, applications, unresolved count and limitations.
    pub metadata: Map<String, Value>,
}

impl<'c> Routing<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Routing {
            cx,
            macros: Macros::default(),
            roots: vec![],
            applications: vec![],
            entities: vec![],
            metadata: Map::new(),
        }
    }

    /// The applications pass: `inputs.application`, or each application whose composer.json requires
    /// laravel/framework, that has route files or a registration of them.
    pub fn find_applications(&mut self) -> Result<()> {
        let (cx, files, definition) = (self.cx, self.cx.files()?, self.cx.definition());
        let read = |path: &str| -> Option<String> {
            files.binary_search_by(|f| f.as_str().cmp(path)).ok()?;
            cx.read_source(path).ok()
        };
        let roots: Vec<String> = match definition["inputs"].get("application") {
            Some(value) => {
                let root = text(value, "inputs.application")?.trim_matches('/').trim_start_matches("./");
                vec![if root.is_empty() || root == "." {
                    String::new()
                } else {
                    format!("{root}/")
                }]
            }
            None => laravel::applications(files, &read),
        };
        // The route files, and the files that register them, which may load routes from anywhere.
        let subjects: Vec<String> = [ROUTE_FILES].iter().chain(&REGISTRATIONS).map(|file| (*file).to_owned()).collect();
        let anchors: Vec<String> = match definition["inputs"].get("application") {
            Some(_) => {
                let root = roots.first().map_or("", String::as_str);
                subjects.iter().map(|file| format!("{root}{file}")).collect()
            }
            None => subjects.iter().map(|file| format!("**/{file}")).collect(),
        };
        let roots: Vec<String> = roots.into_iter().filter(|root| has_routes(files, root)).collect();
        let listed: Vec<String> = files
            .iter()
            .filter(|file| {
                roots.iter().any(|root| {
                    file.strip_prefix(root.as_str())
                        .is_some_and(|f| f.starts_with("routes/") || REGISTRATIONS.contains(&f))
                })
            })
            .cloned()
            .collect();
        // A revision before the application had routes has none.
        let anchors: Vec<&str> = anchors.iter().map(String::as_str).collect();
        cx.subject_matches_any(&anchors, &listed)?;
        self.roots = roots;
        Ok(())
    }

    /// The read pass: each application's routes, middleware and unresolved declarations, with the team's macros.
    pub fn read(&mut self) -> Result<()> {
        let (cx, files) = (self.cx, self.cx.files()?);
        let read = |path: &str| -> Option<String> {
            files.binary_search_by(|f| f.as_str().cmp(path)).ok()?;
            cx.read_source(path).ok()
        };
        for root in &self.roots {
            self.applications.push(read_application(root, files, &read, &self.macros));
        }
        Ok(())
    }

    /// The entities pass: each application's routes, middleware and unresolved declarations as entities.
    pub fn draw(&mut self) -> Result<()> {
        for application in &self.applications {
            let app = application.root.trim_end_matches('/');
            self.entities.extend(build::entities(
                app,
                &application.routes,
                &application.middleware,
                &application.unresolved,
            ));
        }
        Ok(())
    }

    /// The extraction: the entities, and metadata naming the framework, each application and the route files it read,
    /// how many declarations weren't expanded and the limitations, with a diagnostic for each route file the
    /// registration doesn't reach and one when any declaration wasn't expanded.
    fn extraction(self) -> Value {
        let mut unresolved = 0;
        for application in &self.applications {
            unresolved += application.unresolved.len();
            for (file, registered) in &application.files {
                if !registered {
                    self.cx.diagnose(&format!(
                        "{file} isn't registered by {}; its routes are read without a group's middleware or prefix",
                        application.registration
                    ));
                }
            }
        }
        if unresolved > 0 {
            self.cx.diagnose(&format!(
                "{unresolved} routing declarations weren't expanded; they are listed as unresolved entities"
            ));
        }
        let described: Vec<Value> = self
            .applications
            .iter()
            .map(|application| {
                let files: Vec<Value> = application
                    .files
                    .iter()
                    .map(|(file, registered)| json!({"file": file, "registered": registered}))
                    .collect();
                json!({
                    "path": application.root.trim_end_matches('/'),
                    "registration": application.registration,
                    "files": files,
                })
            })
            .collect();
        let mut metadata = self.metadata;
        metadata.insert("framework".into(), json!("laravel"));
        metadata.insert(
            "authority".into(),
            json!("Laravel route files, evaluated statically by Projections"),
        );
        metadata.insert("applications".into(), json!(described));
        metadata.insert("unresolved".into(), json!(unresolved));
        metadata.insert("limitations".into(), json!(LIMITATIONS));
        json!({
            "protocolVersion": 0,
            "schema": "api/v0",
            "entities": self.entities,
            "relationships": [],
            "metadata": metadata,
        })
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut routing = Routing::new(cx);
    for pass in &passes.0 {
        pass.run(&mut routing)?;
    }
    Ok(routing.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}
