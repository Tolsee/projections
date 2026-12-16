//! The `laravel-schema` built-in: [`projections_extractor_laravel_database`]'s default composition of passes, which a
//! team composes its own schema conventions on top of (see that library).

use anyhow::Result;
use projections_extractor_laravel_database::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub const ID: &str = "laravel-schema";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "Laravel schema",
        description: "The tables a Laravel application's migrations build: columns, keys, indexes and foreign keys",
        schema: "database/v0",
        renderer: "database",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({
            "application": "The Laravel application's directory; otherwise every application whose composer.json requires laravel/framework",
            "paths": "More migration directories, as a service provider's loadMigrationsFrom adds them",
            "dump": "The schema dump to start from; default the application's database/schema/<connection>-schema.sql",
        }),
        template_inputs: None,
        template_execution: None,
        detects: &[
            "database/migrations/*.php",
            "**/database/migrations/*.php",
            "database/schema/*-schema.sql",
            "**/database/schema/*-schema.sql",
        ],
    }
}

pub fn requires_trust(_inputs: &Value) -> bool {
    false
}

/// The files whose changes may change what it shows, given `inputs`: its default relevance hints, globs relative to the
/// project ([`projections_extractor_sdk::relevance`]). Soft: they never limit what it reads.
pub fn relevance(inputs: &Value) -> Vec<String> {
    use projections_extractor_sdk::relevance::*;

    const FILES: [&str; 3] = ["database/migrations/*.php", "database/schema/*-schema.sql", "config/database.php"];
    let mut hints = match path(inputs, "application") {
        Some(application) => under(&application, &FILES),
        None => under(
            ".",
            &FILES
                .map(|file| format!("**/{file}"))
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        ),
    };
    hints.extend(globs(inputs, &["paths"]).iter().map(|path| format!("{path}/*.php")));
    hints.extend(named(inputs, &["dump"]));
    hints
}

pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
