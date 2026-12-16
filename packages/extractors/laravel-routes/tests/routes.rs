//! `helpdesk/v1` and `v2` are a Laravel 11 helpdesk's routes a few changes apart, registered by `bootstrap/app.php`;
//! `legacy` is a Laravel 10 application whose `RouteServiceProvider` registers its route files and whose `Http\Kernel`
//! declares its middleware. The renderer scenario's fixtures are the golden extractions; regenerate them with
//! `PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-laravel-routes`.

use projections_extractor_laravel_routes::collect;
use projections_extractor_sdk::testing::{self, golden};
use projections_extractor_sdk::{normalize_extraction, repository_files};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap()
}

fn extract_diagnosed(root: &Path, inputs: Value) -> (Value, String) {
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "routes", "extractor": "laravel-routes", "inputs": inputs});
    let cx = testing::context(root, definition).with_files(files);
    let extraction = testing::extract(&cx, collect).unwrap();
    (extraction, cx.diagnostics())
}

fn extract(root: &Path, inputs: Value) -> Value {
    extract_diagnosed(root, inputs).0
}

/// Each entity as `label  signature`.
fn table(extraction: &Value, kind: &str) -> Vec<String> {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .map(|e| format!("{}  {}", e["label"].as_str().unwrap(), e["data"]["signature"].as_str().unwrap()))
        .collect()
}

fn has(table: &[String], line: &str) {
    assert!(table.iter().any(|l| l == line), "{line} not in {table:#?}");
}

#[test]
fn expands_groups_resources_and_registration_as_route_list_does() {
    let extraction = extract(&fixtures().join("helpdesk/v2"), json!({}));
    assert_eq!(extraction["presence"], "present");
    let routes = table(&extraction, "route");
    let c = "App\\Http\\Controllers";
    for line in [
        // `withRouting(web:)` puts routes/web.php in the web group, and the auth.php it requires with it.
        "GET|HEAD /  Closure as home middleware [web]".to_owned(),
        "GET|HEAD /about  view about as about middleware [web]".to_owned(),
        "ANY /help  redirect /docs/getting-started 302 middleware [web]".to_owned(),
        format!("POST /logout  {c}\\Auth\\SessionController@destroy as logout middleware [web, auth]"),
        format!("POST /login  {c}\\Auth\\SessionController@store middleware [web, guest, throttle:login]"),
        // A resource's actions, with `middlewareFor` on one of them.
        format!("GET|HEAD /tickets/create  {c}\\TicketController@create as tickets.create middleware [web, auth, verified]"),
        format!(
            "DELETE /tickets/{{ticket}}  {c}\\TicketController@destroy as tickets.destroy middleware [web, auth, verified, can:delete,ticket]"
        ),
        // A shallow nested resource's member routes are at its own path.
        format!(
            "POST /tickets/{{ticket}}/comments  {c}\\CommentController@store as tickets.comments.store middleware [web, auth, verified]"
        ),
        format!("PUT|PATCH /comments/{{comment}}  {c}\\CommentController@update as comments.update middleware [web, auth, verified]"),
        format!("GET|HEAD /settings/profile/edit  {c}\\Settings\\ProfileController@edit as profile.edit middleware [web, auth, verified]"),
        // A controller group's methods, a named prefix group's names, and constraints.
        format!(
            "GET|HEAD /admin/teams/{{team:slug}}  {c}\\Admin\\TeamController@show as admin.teams.show middleware [web, auth, can:administer, password.confirm]"
        ),
        format!(
            "GET|HEAD /admin/reports/{{period}}  {c}\\Admin\\ReportController@show as admin.reports.show middleware [web, auth, can:administer, password.confirm] where {{period: week|month|quarter}}"
        ),
        format!(
            "PATCH /tickets/{{ticket}}/close  {c}\\TicketController@close as tickets.close middleware [web, auth, verified] where {{ticket: [0-9]+}}"
        ),
        format!("GET|HEAD /  {c}\\StatusPageController@show as status.show middleware [web] domain {{team}}.status.example.test"),
        format!("GET|HEAD /dev/mail-preview  {c}\\Dev\\MailPreviewController middleware [web] if (app()->environment('local'))"),
        // `withRouting(api:)` prefixes `api` and adds the api group; `apiResource` has no create or edit.
        format!(
            "GET|HEAD /api/v2/tickets/{{ticket}}  {c}\\Api\\V2\\TicketController@show as api.v2.tickets.show middleware [api, auth:sanctum, ability:tickets:read]"
        ),
        "GET|HEAD /api/status  Closure middleware [api] withoutMiddleware [throttle:api]".to_owned(),
        "GET|HEAD /up  health check".to_owned(),
        // `then:` registers routes/webhooks.php under its own group; a loop over a literal list is expanded.
        format!("POST /webhooks/mail/ses  {c}\\Webhooks\\MailWebhookController@handle as webhooks.mail.ses middleware [webhooks]"),
    ] {
        has(&routes, &line);
    }
    assert!(
        !routes.iter().any(|r| r.starts_with("GET|HEAD /api/v1/tickets/create")),
        "{routes:#?}"
    );
    // routes/console.php declares commands, not routes.
    let files = &extraction["metadata"]["applications"][0]["files"];
    assert_eq!(files.as_array().unwrap().len(), 4, "{files}");
}

#[test]
fn middleware_configuration_and_unexpanded_declarations_are_entities() {
    let (extraction, diagnostics) = extract_diagnosed(&fixtures().join("helpdesk/v2"), json!({}));
    let middleware = table(&extraction, "middleware");
    has(
        &middleware,
        "web  append App\\Http\\Middleware\\HandleInertiaRequests, append Illuminate\\Http\\Middleware\\AddLinkHeadersForPreloadedAssets",
    );
    has(&middleware, "ability  Laravel\\Sanctum\\Http\\Middleware\\CheckForAnyAbility");
    has(
        &middleware,
        "webhooks  App\\Http\\Middleware\\VerifyWebhookSignature, throttle:120,1",
    );
    has(&middleware, "validateCsrfTokens  except: ['webhooks/*']");
    let unresolved = table(&extraction, "unresolved");
    assert_eq!(unresolved, ["Route::feeds()  a Route method Projections doesn't expand"]);
    assert!(diagnostics.contains("1 routing declarations weren't expanded"), "{diagnostics}");
}

#[test]
fn an_older_application_s_provider_kernel_and_unregistered_files_are_read() {
    let (extraction, diagnostics) = extract_diagnosed(&fixtures().join("legacy"), json!({}));
    let routes = table(&extraction, "route");
    // The provider's `namespace` qualifies string actions; `Route::group([...])` nests its attributes.
    has(
        &routes,
        "GET|HEAD /  App\\Http\\Controllers\\HomeController@index as home middleware [web]",
    );
    has(
        &routes,
        "GET|HEAD /account/invoices/{invoice}  App\\Http\\Controllers\\Billing\\InvoiceController@show as account.invoices.show middleware [web, auth]",
    );
    has(&routes, "GET|HEAD /api/user  Closure middleware [api, auth:sanctum]");
    has(
        &routes,
        "GET|HEAD /partners/{partner}  App\\Http\\Controllers\\PartnerController@show",
    );
    let middleware = table(&extraction, "middleware");
    has(
        &middleware,
        "api  throttle:api, Illuminate\\Routing\\Middleware\\SubstituteBindings",
    );
    has(&middleware, "auth  App\\Http\\Middleware\\Authenticate");
    has(
        &table(&extraction, "unresolved"),
        "Auth::routes(['register' => false])  adds a package's routes, which aren't expanded",
    );
    assert!(diagnostics.contains("routes/partners.php isn't registered"), "{diagnostics}");
    assert_eq!(
        extraction["metadata"]["applications"][0]["registration"],
        "app/Providers/RouteServiceProvider.php"
    );
}

#[test]
fn only_laravel_applications_are_read_and_a_revision_without_routes_is_absent() {
    let root = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let full = root.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    };
    write("shop/composer.json", r#"{"require": {"laravel/framework": "^11.0"}}"#);
    write("shop/routes/web.php", "<?php\nRoute::get('/cart', CartController::class);\n");
    write("tool/composer.json", r#"{"require": {"illuminate/routing": "^11.0"}}"#);
    write("tool/routes/web.php", "<?php\nRoute::get('/tool', ToolController::class);\n");
    let extraction = extract(root.path(), json!({}));
    let ids: Vec<&str> = extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["route:shop:/cart GET|HEAD"]);
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(extract(empty.path(), json!({}))["presence"], "absent");
}

/// The `api` renderer's scenario fixtures are these revisions' extractions, as the runner normalizes them.
#[test]
fn the_api_renderer_scenario_is_this_extractor_s_output() {
    let renderer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../renderers/api/fixtures");
    for (revision, name) in [("v1", "laravel-before.json"), ("v2", "laravel-after.json")] {
        let extraction = normalize_extraction(&extract(&fixtures().join("helpdesk").join(revision), json!({}))).unwrap();
        golden(&renderer.join(name), &extraction);
    }
}

#[test]
fn a_registration_alone_presents_the_routes_it_loads_as_laravel_keeps_them() {
    let root = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let full = root.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    };
    write("composer.json", r#"{"require": {"laravel/framework": "^11.0"}}"#);
    // No routes/ directory: the routing callback loads a file of its own.
    write(
        "bootstrap/app.php",
        "<?php\nreturn Application::configure(basePath: dirname(__DIR__))\n    ->withRouting(using: function () {\n        Route::middleware('api')->group(base_path('app/Http/Routes/api.php'));\n    })\n    ->create();\n",
    );
    write(
        "app/Http/Routes/api.php",
        "<?php\n\
         Route::get('/status', 'StatusController@old');\n\
         Route::get('/status', 'StatusController@show');\n\
         Route::get('/reports', ['uses' => 'ReportController@index', 'as' => 'reports', 'middleware' => ['auth', 'can:report']]);\n\
         Route::resource('tickets', TicketController::class)->only(['index', 'destroy'])->withoutMiddlewareFor('destroy', 'api');\n\
         if (true) {\n    return;\n}\n\
         Route::get('/unreachable', 'UnreachableController@show');\n",
    );
    let (extraction, _) = extract_diagnosed(root.path(), json!({"application": "."}));
    assert_eq!(extraction["presence"], "present");
    let routes = table(&extraction, "route");
    // The later registration of `/status` replaces the earlier, as Laravel's route collection does.
    assert_eq!(
        routes.iter().filter(|line| line.starts_with("GET|HEAD /status")).count(),
        1,
        "{routes:#?}"
    );
    has(&routes, "GET|HEAD /status  StatusController@show middleware [api]");
    has(
        &routes,
        "GET|HEAD /reports  ReportController@index as reports middleware [api, auth, can:report]",
    );
    has(
        &routes,
        "GET|HEAD /tickets  TicketController@index as tickets.index middleware [api]",
    );
    has(
        &routes,
        "DELETE /tickets/{ticket}  TicketController@destroy as tickets.destroy middleware [api] withoutMiddleware [api]",
    );
    assert!(!routes.iter().any(|line| line.contains("/unreachable")), "{routes:#?}");
}
