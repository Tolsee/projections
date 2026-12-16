//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's schema conventions composed on top
//! of the built-in's default composition, through the public library alone, without changing the built-in. Its macros
//! are the example the README's "Extending" section shows.

use projections_extractor_laravel_database::{Macro, PASS_APPLY, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Map, Value, json};
use std::fs;

const USERS: &str = r#"<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration {
    public function up(): void
    {
        Schema::create('users', function (Blueprint $table) {
            $table->id();
            $table->string('email')->unique();
        });
    }
};
"#;

const INVOICES: &str = r#"<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration {
    public function up(): void
    {
        Schema::create('invoices', function (Blueprint $table) {
            $table->id();
            $table->money('total');
            $table->auditColumns();
        });
        Schema::create('telescope_entries', function (Blueprint $table) {
            $table->id();
        });
    }
};
"#;

/// The team's macros: `$table->auditColumns()` records who created and last changed a row, and
/// `$table->money($name)` is an amount in the team's precision, never negative.
fn macros() -> Pass {
    Pass::new("macros", |schema| {
        schema.macros.define(
            "auditColumns",
            Macro::new(|_| {
                Ok("$table->foreignId('created_by')->nullable()->constrained('users');\n\
                    $table->foreignId('updated_by')->nullable()->constrained('users');"
                    .into())
            }),
        );
        schema.macros.define(
            "money",
            Macro::new(|call| match call.text(0, "name") {
                Some(name) => Ok(format!("$table->decimal('{name}', 12, 2)->unsigned();")),
                None => Err("money takes the column's name".into()),
            }),
        );
        Ok(())
    })
}

/// The team's tooling tables (Laravel Telescope's) aren't its schema.
fn without_tooling() -> Pass {
    Pass::new("without-tooling", |schema| {
        for applied in &mut schema.states {
            applied.state.tables.retain(|table| !table.name.starts_with("telescope_"));
        }
        Ok(())
    })
}

/// The conventions on top of the built-in.
fn compose() -> Passes {
    defaults().before(PASS_APPLY, [macros()]).after(PASS_APPLY, [without_tooling()])
}

/// The extraction `passes` make of an application whose second migration is `invoices`.
fn extraction(passes: Passes, invoices: &str) -> Value {
    let root = tempfile::tempdir().unwrap();
    let migrations = root.path().join("database/migrations");
    fs::create_dir_all(&migrations).unwrap();
    fs::write(root.path().join("composer.json"), r#"{"require": {"laravel/framework": "^11.0"}}"#).unwrap();
    fs::write(migrations.join("2024_01_01_000000_create_users_table.php"), USERS).unwrap();
    fs::write(migrations.join("2024_01_02_000000_create_invoices_table.php"), invoices).unwrap();
    let definition = json!({"id": "schema", "extractor": "laravel-schema", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(repository_files(root.path()).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes)).unwrap()
}

fn entities(extraction: &Value) -> Map<String, Value> {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| (entity["id"].as_str().unwrap().to_owned(), entity.clone()))
        .collect()
}

fn unresolved(extraction: &Value) -> Vec<(u64, String)> {
    extraction["metadata"]["unresolved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["line"].as_u64().unwrap(), item["reason"].as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn a_teams_schema_conventions_compose_on_the_default() {
    let built_in = extraction(defaults(), INVOICES);
    let extended = extraction(compose(), INVOICES);

    // The built-in can't know the macros: both calls are unresolved, and the tooling table is listed.
    assert_eq!(unresolved(&built_in).len(), 2, "{:?}", unresolved(&built_in));
    assert!(entities(&built_in).contains_key("table:telescope_entries"));
    assert!(unresolved(&extended).is_empty(), "{:?}", unresolved(&extended));
    let tables = entities(&extended);
    assert!(!tables.contains_key("table:telescope_entries"), "{:?}", tables.keys());

    let total = &tables["column:invoices/total"];
    assert_eq!(total["data"]["type"], "decimal(12, 2)");
    assert_eq!(total["data"]["unsigned"], true);
    assert_eq!(total["evidence"][0]["location"]["line"], 12);
    let created_by = &tables["column:invoices/created_by"];
    assert_eq!(created_by["data"]["nullable"], true);
    assert_eq!(created_by["evidence"][0]["location"]["line"], 13);
    assert!(tables.contains_key("column:invoices/updated_by"), "{:?}", tables.keys());
    let references = extended["relationships"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|relationship| relationship["kind"] == "references" && relationship["to"] == "table:users")
        .count();
    assert_eq!(references, 2, "{}", extended["relationships"]);

    // Everything else the built-in draws is there, as the built-in draws it.
    for (id, entity) in entities(&built_in).iter().filter(|(id, _)| !id.contains("telescope_")) {
        assert_eq!(tables.get(id), Some(entity), "{id}");
    }
}

#[test]
fn a_macro_that_cant_apply_is_listed_at_its_call() {
    let invoices = INVOICES
        .replace("$table->money('total');", "$table->money($name);")
        .replace("$table->auditColumns();", "$table->auditColumns()->comment('who');");
    let extended = extraction(compose(), &invoices);
    let reasons = unresolved(&extended);
    assert!(reasons.contains(&(12, "money takes the column's name".into())), "{reasons:?}");
    assert!(reasons.contains(&(13, "calls a method on what a macro adds".into())), "{reasons:?}");
}

#[test]
fn each_state_keeps_its_application_when_a_pass_reorders_them() {
    let root = tempfile::tempdir().unwrap();
    for (app, migration) in [("admin", INVOICES), ("api", USERS)] {
        let migrations = root.path().join(app).join("database/migrations");
        fs::create_dir_all(&migrations).unwrap();
        fs::write(
            root.path().join(app).join("composer.json"),
            r#"{"require": {"laravel/framework": "^11.0"}}"#,
        )
        .unwrap();
        fs::write(migrations.join("2024_01_01_000000_create_tables.php"), migration).unwrap();
    }
    let reversed = Pass::new("reversed", |schema| {
        schema.states.reverse();
        Ok(())
    });
    let definition = json!({"id": "schema", "extractor": "laravel-schema", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(repository_files(root.path()).unwrap());
    let extraction = testing::extract(&cx, |cx| extract(cx, defaults().after(PASS_APPLY, [reversed]))).unwrap();
    let tables = entities(&extraction);
    assert!(tables.contains_key("table:api/users"), "{:?}", tables.keys());
    assert!(tables.contains_key("table:admin/invoices"), "{:?}", tables.keys());
    let applications = &extraction["metadata"]["applications"];
    assert_eq!(applications[0]["path"], "api");
    assert_eq!(
        applications[0]["migrations"][0]["source"],
        "api/database/migrations/2024_01_01_000000_create_tables.php"
    );
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let root = tempfile::tempdir().unwrap();
    let definition = json!({"id": "schema", "extractor": "laravel-schema", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(vec![]);
    let error = extract(&cx, defaults().after("migrations", [macros()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `migrations`") && error.contains("files, apply, tables"),
        "{error}"
    );
}
