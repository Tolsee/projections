//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's routing conventions composed on
//! top of the built-in's default composition, through the public library alone, without changing the built-in. Its
//! macros are the example the README's "Extending" section shows.

use projections_extractor_laravel_routing::{Macro, PASS_READ, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Map, Value, json};
use std::fs;

const WEB: &str = r#"<?php

use App\Http\Controllers\PageController;
use App\Http\Controllers\InvoiceController;
use Illuminate\Support\Facades\Route;

Route::get('/', [PageController::class, 'home'])->name('home');
Route::healthCheck();

Route::middleware('auth')->group(function () {
    Route::tenantResource('invoices', InvoiceController::class);
    Route::get('/_debug/routes', [PageController::class, 'routes']);
});
"#;

/// The team's macros: `Route::healthCheck()` is the health route every service has, and
/// `Route::tenantResource($name, $controller)` an API resource under the tenant's prefix, through its middleware.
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

/// The team's routes under `/_debug` are local tooling, not its API.
fn without_debug() -> Pass {
    Pass::new("without-debug", |routing| {
        for application in &mut routing.applications {
            application.routes.retain(|route| !route.path.starts_with("/_debug/"));
        }
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults().before(PASS_READ, [macros()]).after(PASS_READ, [without_debug()])
}

/// The entities `passes` draw of an application whose `routes/web.php` is `web`, by ID.
fn entities(passes: Passes, web: &str) -> Map<String, Value> {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("routes")).unwrap();
    fs::write(root.path().join("composer.json"), r#"{"require": {"laravel/framework": "^11.0"}}"#).unwrap();
    fs::write(root.path().join("routes/web.php"), web).unwrap();
    let definition = json!({"id": "routes", "extractor": "laravel-routes", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(repository_files(root.path()).unwrap());
    let extraction = testing::extract(&cx, |cx| extract(cx, passes)).unwrap();
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| (entity["id"].as_str().unwrap().to_owned(), entity.clone()))
        .collect()
}

fn unresolved(entities: &Map<String, Value>) -> Vec<&str> {
    entities
        .keys()
        .filter(|id| id.starts_with("unresolved:"))
        .map(String::as_str)
        .collect()
}

#[test]
fn a_teams_routing_conventions_compose_on_the_default() {
    let built_in = entities(defaults(), WEB);
    let extended = entities(compose(), WEB);

    // The built-in can't know the macros: both calls are unresolved, and the debug route is listed.
    assert_eq!(unresolved(&built_in).len(), 2, "{:?}", built_in.keys());
    assert!(built_in.contains_key("route:/_debug/routes GET|HEAD"), "{:?}", built_in.keys());
    assert!(unresolved(&extended).is_empty(), "{:?}", extended.keys());
    assert!(!extended.contains_key("route:/_debug/routes GET|HEAD"), "{:?}", extended.keys());

    let health = &extended["route:/up GET|HEAD"];
    assert_eq!(
        health["data"]["signature"],
        "App\\Http\\Controllers\\HealthController as health middleware [web]"
    );
    assert_eq!(health["evidence"][0]["location"]["line"], 8);
    let invoices = &extended["route:/t/{tenant}/invoices/{invoice} GET|HEAD"];
    assert_eq!(
        invoices["data"]["signature"],
        "App\\Http\\Controllers\\InvoiceController@show as invoices.show middleware [web, auth, tenant]"
    );
    assert!(
        extended.contains_key("route:/t/{tenant}/invoices GET|HEAD"),
        "{:?}",
        extended.keys()
    );
    assert!(!extended.contains_key("route:/t/{tenant}/invoices POST"), "{:?}", extended.keys());

    // Everything else the built-in draws is there, as the built-in draws it.
    for (id, entity) in built_in
        .iter()
        .filter(|(id, _)| !id.starts_with("unresolved:") && *id != "route:/_debug/routes GET|HEAD")
    {
        assert_eq!(extended.get(id), Some(entity), "{id}");
    }
}

#[test]
fn a_macro_that_cant_expand_is_listed_at_its_call() {
    let web = "<?php\nRoute::healthCheck();\nRoute::tenantResource('invoices');\nRoute::healthCheck()->name('up');\nRoute::broken();\n";
    let broken = Pass::new("broken", |routing| {
        routing.macros.define("broken", Macro::new(|_| Ok("Route::get('/a', ".into())));
        Ok(())
    });
    let extended = entities(compose().before(PASS_READ, [broken]), web);
    let reasons: Vec<(u64, &str)> = extended
        .values()
        .filter(|entity| entity["kind"] == "unresolved")
        .map(|entity| {
            (
                entity["evidence"][0]["location"]["line"].as_u64().unwrap(),
                entity["data"]["reason"].as_str().unwrap(),
            )
        })
        .collect();
    assert!(
        reasons.contains(&(3, "tenantResource takes a name and a controller")),
        "{reasons:?}"
    );
    assert!(reasons.contains(&(4, "calls a method on what a macro declares")), "{reasons:?}");
    // PHP the reader can't parse is listed, at the call, with why.
    assert!(reasons.contains(&(5, "unexpected end of file")), "{reasons:?}");
    assert!(extended.contains_key("route:/up GET|HEAD"), "{:?}", extended.keys());
}

#[test]
fn a_macros_arguments_bind_by_name_as_php_binds_them() {
    let web = "<?php\nRoute::tenantResource(controller: \\App\\Http\\Controllers\\InvoiceController::class, name: 'invoices');\nRoute::tenantResource(...$resource);\n";
    let extended = entities(compose(), web);
    let index = &extended["route:/t/{tenant}/invoices GET|HEAD"];
    assert_eq!(
        index["data"]["signature"],
        "App\\Http\\Controllers\\InvoiceController@index as invoices.index middleware [web, tenant]"
    );
    let spread: Vec<&Value> = extended.values().filter(|entity| entity["kind"] == "unresolved").collect();
    assert_eq!(spread.len(), 1, "{spread:?}");
    assert_eq!(spread[0]["evidence"][0]["location"]["line"], 3);
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let root = tempfile::tempdir().unwrap();
    let definition = json!({"id": "routes", "extractor": "laravel-routes", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(vec![]);
    let error = extract(&cx, defaults().after("routes", [macros()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `routes`") && error.contains("applications, read, entities"),
        "{error}"
    );
}

#[test]
fn a_route_reads_as_its_signature() {
    let built_in = entities(defaults(), WEB);
    let home = &built_in["route:/ GET|HEAD"];
    assert_eq!(
        home["data"]["signature"],
        "App\\Http\\Controllers\\PageController@home as home middleware [web]"
    );
}
