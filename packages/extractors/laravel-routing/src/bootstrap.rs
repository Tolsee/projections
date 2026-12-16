//! How an application registers its route files: Laravel 11's `withRouting(...)` in `bootstrap/app.php`, or an older
//! application's `RouteServiceProvider`, with Laravel's own defaults when it has neither. Its middleware configuration
//! is read alongside.

use crate::middleware;
use crate::route::{Action, Group, Route};
use crate::router::{Env, Router, class_members};
use projections_extractor_php_support::{Expr, Literal, Member, Names, StmtKind, bind, chain, parse};
use std::collections::BTreeMap;

/// The route files Laravel itself loads for other purposes: console commands and broadcast channels.
const NOT_HTTP: [&str; 2] = ["console.php", "channels.php"];
/// `withRouting`'s parameters, in order.
const WITH_ROUTING: [&str; 9] = [
    "using",
    "web",
    "api",
    "commands",
    "channels",
    "pages",
    "health",
    "apiPrefix",
    "then",
];
/// The prefix of the API's routes unless `apiPrefix` says otherwise.
const API_PREFIX: &str = "api";

/// Where an application registers its routes, as metadata names it.
pub fn register(router: &mut Router, files: &[String]) -> &'static str {
    let root = router.root.clone();
    let mut registration = None;
    let bootstrap = format!("{root}bootstrap/app.php");
    if files.contains(&bootstrap) && bootstrap_file(router, &bootstrap) {
        registration = Some("bootstrap/app.php");
    }
    let kernel = format!("{root}app/Http/Kernel.php");
    if files.contains(&kernel) {
        kernel_file(router, &kernel);
    }
    let provider = format!("{root}app/Providers/RouteServiceProvider.php");
    if registration.is_none() && files.contains(&provider) && provider_file(router, &provider) {
        registration = Some("app/Providers/RouteServiceProvider.php");
    }
    if registration.is_none() {
        let web = format!("{root}routes/web.php");
        if files.contains(&web) {
            router.file(&web, &middleware_group("web", ""), true, None);
        }
        let api = format!("{root}routes/api.php");
        if files.contains(&api) {
            router.file(&api, &middleware_group("api", API_PREFIX), true, None);
        }
    }
    // Route files nothing registers: read as written, without a group's attributes.
    let directory = format!("{root}routes/");
    for file in files {
        let Some(name) = file.strip_prefix(&directory) else { continue };
        if name.contains('/') || !name.ends_with(".php") || NOT_HTTP.contains(&name) || router.visited(file) {
            continue;
        }
        router.file(file, &Group::default(), false, None);
    }
    registration.unwrap_or("Laravel's default route files")
}

fn middleware_group(middleware: &str, prefix: &str) -> Group {
    Group {
        middleware: vec![middleware.to_owned()],
        prefix: prefix.to_owned(),
        ..Group::default()
    }
}

/// Reads `bootstrap/app.php`: its `withRouting` and `withMiddleware`. Whether it has a `withRouting`.
fn bootstrap_file(router: &mut Router, path: &str) -> bool {
    let Some(source) = router.source(path) else { return false };
    let Ok(statements) = parse(&source, path) else { return false };
    let names = Names::of(&statements);
    let mut env = Env {
        path,
        source: &source,
        names: &names,
        variables: BTreeMap::new(),
        properties: BTreeMap::new(),
        methods: BTreeMap::new(),
    };
    let mut routing = false;
    for statement in &statements {
        let expr = match &statement.kind {
            StmtKind::Return(Some(expr)) | StmtKind::Expr(expr) => expr,
            _ => continue,
        };
        let expr = match &expr.kind {
            projections_extractor_php_support::ExprKind::Assign { value, .. } => value.as_ref(),
            _ => expr,
        };
        let Some(calls) = chain(expr) else { continue };
        for link in &calls.links {
            match link.name.to_ascii_lowercase().as_str() {
                "withrouting" => {
                    routing = true;
                    with_routing(router, &mut env, link);
                }
                "withmiddleware" => {
                    if let Some(function) = link.args.first().and_then(|a| middleware::closure(&a.value)) {
                        middleware::configure(router, &mut env, function);
                    }
                }
                _ => {}
            }
        }
    }
    routing
}

/// `withRouting(web: ..., api: ..., health: '/up', then: ...)`, or `using:` in their place.
fn with_routing(router: &mut Router, env: &mut Env, link: &projections_extractor_php_support::Link) {
    let none = Group::default();
    let Some(args) = bind(link.args, &WITH_ROUTING) else {
        return router.unresolved(env, link.expr, "withRouting's arguments are spread", &none);
    };
    let at = |name: &str| WITH_ROUTING.iter().position(|p| *p == name).and_then(|i| args[i]);
    if let Some(using) = at("using") {
        match middleware::closure(using) {
            Some(function) => router.body(env, &function.body, &none),
            None => router.unresolved(env, using, "the routing callback isn't a closure", &none),
        }
        return;
    }
    let files = |router: &Router, env: &Env, expr: &Expr| router.literal(env, expr).and_then(|l| l.strings());
    if let Some(web) = at("web") {
        match files(router, env, web) {
            Some(paths) => paths
                .iter()
                .for_each(|path| router.file(path, &middleware_group("web", ""), true, Some((env, web)))),
            None => router.unresolved(env, web, "the web route files are computed", &none),
        }
    }
    if let Some(api) = at("api") {
        let prefix = match at("apiPrefix") {
            Some(prefix) => router.string(env, Some(prefix)),
            None => Some(API_PREFIX.to_owned()),
        };
        match (files(router, env, api), prefix) {
            (Some(paths), Some(prefix)) => paths
                .iter()
                .for_each(|path| router.file(path, &middleware_group("api", &prefix), true, Some((env, api)))),
            _ => router.unresolved(env, api, "the API route files or prefix are computed", &none),
        }
    }
    if let Some(health) = at("health") {
        match router.string(env, Some(health)) {
            Some(path) => router.out.routes.push(Route::new(
                vec!["GET".into(), "HEAD".into()],
                &path,
                Action::Health,
                &none,
                env.path,
                health.line,
            )),
            None => router.unresolved(env, health, "the health check's path is computed", &none),
        }
    }
    if let Some(pages) = at("pages") {
        router.unresolved(env, pages, "Folio's page routes aren't expanded", &none);
    }
    if let Some(channels) = at("channels") {
        router.unresolved(env, channels, "broadcasting's channel authorization route isn't expanded", &none);
    }
    if let Some(then) = at("then") {
        match middleware::closure(then) {
            Some(function) => router.body(env, &function.body, &none),
            None => router.unresolved(env, then, "the then callback isn't a closure", &none),
        }
    }
}

/// Reads an older application's `RouteServiceProvider`: its `boot()` and `map()`. Whether it registers routes.
fn provider_file(router: &mut Router, path: &str) -> bool {
    let Some(source) = router.source(path) else { return false };
    let Ok(statements) = parse(&source, path) else { return false };
    let names = Names::of(&statements);
    let mut env = Env {
        path,
        source: &source,
        names: &names,
        variables: BTreeMap::new(),
        properties: BTreeMap::new(),
        methods: BTreeMap::new(),
    };
    let Some((properties, methods)) = class_members(&statements, router, &env) else {
        return false;
    };
    env.properties = properties;
    env.methods = methods;
    let before = router.out.files.len();
    for method in ["boot", "map"] {
        router.method(&mut env, method, &Group::default());
    }
    router.out.files.len() > before
}

/// Reads an older application's `app/Http/Kernel.php` middleware.
fn kernel_file(router: &mut Router, path: &str) {
    let Some(source) = router.source(path) else { return };
    let Ok(statements) = parse(&source, path) else { return };
    let names = Names::of(&statements);
    let env = Env {
        path,
        source: &source,
        names: &names,
        variables: BTreeMap::new(),
        properties: BTreeMap::new(),
        methods: BTreeMap::new(),
    };
    let Some((properties, _)) = class_members(&statements, router, &env) else {
        return;
    };
    let mut lines = BTreeMap::new();
    let class = statements.iter().find_map(|s| match &s.kind {
        StmtKind::Class(class) => Some(class),
        StmtKind::Namespace { body: Some(body), .. } => body.iter().find_map(|s| match &s.kind {
            StmtKind::Class(class) => Some(class),
            _ => None,
        }),
        _ => None,
    });
    for member in class.map(|c| c.members.as_slice()).unwrap_or_default() {
        if let Member::Property { name, line, .. } = member {
            lines.insert(name.clone(), *line);
        }
    }
    let properties: BTreeMap<String, Literal> = properties;
    middleware::kernel(router, &env, &properties, &lines);
}
