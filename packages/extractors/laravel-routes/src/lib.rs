//! The `laravel-routes` built-in: [`projections_extractor_laravel_routing`]'s default composition of passes, which a
//! team composes its own routing conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_laravel_routing::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "laravel-routes";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Laravel routes",
        description: "A Laravel application's routes: each route's verbs, path, controller action, name and middleware",
        schema: "api/v0",
        renderer: "api",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({
            "application": "The Laravel application's directory; otherwise every application whose composer.json requires laravel/framework",
        }),
        template_inputs: None,
        template_execution: None,
        detects: &["routes/*.php", "**/routes/*.php"],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    const FILES: [&str; 4] = [
        "routes/**",
        "bootstrap/app.php",
        "app/Providers/RouteServiceProvider.php",
        "app/Http/Kernel.php",
    ];
    match path(inputs, "application") {
        Some(application) => under(&application, &FILES),
        None => {
            let anywhere: Vec<String> = FILES.iter().map(|file| format!("**/{file}")).collect();
            under(".", &anywhere.iter().map(String::as_str).collect::<Vec<_>>())
        }
    }
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
