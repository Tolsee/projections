//! OpenRewrite data tables a project's own OpenRewrite or Moderne run produced (`TypeUses`, `MethodCalls` and
//! `DependenciesInUse`, exported as CSV): which external packages (or types) each source file uses, grouped in its
//! build module, and each build project's resolved dependencies.
//!
//! The built-in is composable (see docs/design/decomposable-built-ins.md): everything it extracts is the public
//! `projections-extractor-openrewrite` library, and its extraction is that library's default composition,
//! `extract(cx, defaults())`, as a custom extractor that composes its own conventions on top runs it. This crate only
//! describes it.

use anyhow::Result;
use projections_extractor_openrewrite::{defaults, extract};
use projections_extractor_sdk::{Context, Descriptor, Trust};
use serde_json::{Value, json};

pub use projections_extractor_openrewrite::SCHEMA;

pub const ID: &str = "openrewrite-data-tables";

pub fn descriptor() -> Descriptor {
    Descriptor {
        id: ID,
        title: "OpenRewrite data tables",
        description: "External packages used by each Java source file and each build project's dependencies, read from exported OpenRewrite or Moderne data tables",
        schema: SCHEMA,
        renderer: "architecture",
        trust: Trust::None,
        access: projections_extractor_sdk::Access::Files,
        determinism: projections_extractor_sdk::Determinism::Pure,
        inputs: json!({
            "tables": "Directory (or array of directories and .csv files) with exported data tables; default the one directory with files named after the tables, or the newest of several timestamped runs in the same directory; directories elsewhere fail",
            "detail": "Granularity: package (default, packages used per source file) or type (types drawn inside each package)",
            "packages": "Array of package prefixes to include; default every package in the tables",
            "projects": "Map of build project names (DependenciesInUse's projectName) to module directories when a name differs from its directory",
            "root": "Project-relative directory the tables' sourceFile paths are relative to; default the repository's root, which OpenRewrite's plugins and Moderne write them relative to"
        }),
        template_inputs: None,
        template_execution: None,
        detects: &[
            "**/org.openrewrite.java.table.TypeUses.csv",
            "**/org.openrewrite.java.table.MethodCalls.csv",
            "**/org.openrewrite.maven.table.DependenciesInUse.csv",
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

    let tables = named(inputs, &["tables"]);
    if tables.is_empty() {
        under(".", descriptor().detects)
    } else {
        tables
    }
}

/// The repository files that configure what it reads without being what it describes, given `inputs`: the declarative
/// recipe file the OpenRewrite run loads (`rewrite.yml`, which the Maven and Gradle plugins read from the directory it
/// ran in, `inputs.root`). Narrowing a recipe's type pattern there changes the tables, and so the extraction, without a
/// change to the code. Project-relative, like `relevance`.
pub fn configuration(inputs: &Value) -> Vec<String> {
    const RECIPE: &str = "rewrite.yml";
    match inputs.get("root").and_then(Value::as_str).map(|root| root.trim_end_matches('/')) {
        // The directory is literal: its glob characters (`[`, `*`) are escaped as one-character classes.
        Some(root) if !root.is_empty() && root != "." => vec![format!("{}/{RECIPE}", glob_literal(root))],
        _ => vec![RECIPE.to_owned()],
    }
}

/// `literal`, a path, as a glob that matches exactly it: each glob character as a one-character class (`[*]`).
fn glob_literal(literal: &str) -> String {
    literal
        .chars()
        .map(|character| {
            if "*?[{}".contains(character) {
                format!("[{character}]")
            } else {
                character.to_string()
            }
        })
        .collect()
}

/// The default composition of the `openrewrite` library's passes.
pub fn collect(cx: &Context) -> Result<Value> {
    extract(cx, defaults())
}
