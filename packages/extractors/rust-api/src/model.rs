//! rustdoc JSON (format 61) to `api/v0`: every item reachable from the crate
//! root through public modules and re-exports, including the items a glob or
//! named re-export brings from another crate whose rustdoc JSON is given, with
//! its signature and the contract facts the Cargo SemVer reference's rules
//! inspect, in the language-neutral terms of `packages/schemas/src/domains.ts`;
//! the Rust-only ones are in `contract.native` (see the README).

mod builder;
mod contract;
mod exports;
mod function;
mod generics;
mod impls;
mod items;
mod rustdoc;
mod structures;
mod traits;
mod types;

use anyhow::{Context, Result, ensure};
use builder::{Builder, Document};
use contract::api_contract;
use projections_extractor_sdk::extraction;
use rustdoc::{inner, key, public};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

/// The rustdoc JSON format versions this converter reads.
pub const FORMAT_VERSIONS: RangeInclusive<u64> = 61..=61;

/// Another crate's rustdoc JSON, and the names documents know that crate by:
/// `(document, crate name)` pairs, where document 0 is the documented crate's
/// and document `n` the `n`th dependency's.
pub struct Dependency {
    pub document: Value,
    pub names: Vec<(usize, String)>,
}

/// Converts a rustdoc JSON document; `dependencies` are other crates'
/// documents, whose items re-exports of those crates expand to. `base` is
/// the directory (relative to the repository root) span file names are
/// relative to.
pub fn api(document: &Value, dependencies: &[Dependency], base: &str) -> Result<Value> {
    Ok(convert(document, dependencies, base)?.extraction)
}

/// An extraction converted from rustdoc JSON, with the item each entity is drawn from.
pub struct Converted {
    /// The `api/v0` extraction.
    pub extraction: Value,
    /// Each entity's rustdoc item, by entity ID: its document (0 for the crate's, then its dependencies' in order) and
    /// the item's ID in that document's `index`.
    pub sources: BTreeMap<String, (usize, String)>,
}

/// [`api`], with the rustdoc item each entity is drawn from.
pub fn convert(document: &Value, dependencies: &[Dependency], base: &str) -> Result<Converted> {
    let version = format_version(document)?;
    let mut documents = vec![read(document)?];
    let mut links = BTreeMap::new();
    for (number, dependency) in dependencies.iter().enumerate() {
        ensure!(
            format_version(&dependency.document)? == version,
            "a dependency's rustdoc JSON has another format than the crate's"
        );
        documents.push(read(&dependency.document)?);
        for name in &dependency.names {
            links.insert(name.clone(), number + 1);
        }
    }
    let (name, index) = (documents[0].name, documents[0].index);
    let crate_item = &index[&documents[0].root];
    let mut builder = Builder {
        documents,
        links,
        current: 0,
        base,
        reachable: BTreeSet::new(),
        entities: BTreeMap::new(),
        relationships: Vec::new(),
        emitted: BTreeMap::new(),
        limitations: BTreeSet::new(),
        sources: BTreeMap::new(),
    };
    for document in 0..builder.documents.len() {
        let root = builder.documents[document].root.clone();
        builder.within(document, |builder| builder.reach(&root, &mut BTreeSet::new()));
    }
    for document in 1..builder.documents.len() {
        builder.documents[document].origins = builder.origins(document)?;
    }
    let crate_id = format!("rust:{name}");
    builder.entity(
        &crate_id,
        "crate",
        name,
        format!("crate {name}"),
        api_contract("package", "crate", json!({})),
        crate_item,
    );
    builder.module(crate_item, &crate_id, name)?;
    let mut entities: Vec<Value> = builder.entities.into_values().collect();
    entities.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut relationships = builder.relationships;
    relationships.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    relationships.dedup_by(|a, b| a["id"] == b["id"]);
    let mut metadata = json!({"ecosystem": "rust", "crate": name, "rustdocFormat": version});
    if let Some(crate_version) = document["crate_version"].as_str() {
        metadata["crateVersion"] = json!(crate_version);
    }
    if !builder.limitations.is_empty() {
        metadata["limitations"] = json!(builder.limitations);
    }
    Ok(Converted {
        extraction: extraction("api/v0", entities, relationships, Some(metadata)),
        sources: builder.sources,
    })
}

/// The other crates a document's public glob re-exports (`pub use other::*`,
/// `pub use other::module::*`) read from, by crate name.
pub(crate) fn glob_crates(document: &Value) -> BTreeSet<String> {
    re_exported_crates(document, true)
}

/// The other crates a document's public named re-exports (`pub use other::Item`,
/// `pub use other::{a, b}`) read from, by crate name.
pub(crate) fn named_crates(document: &Value) -> BTreeSet<String> {
    re_exported_crates(document, false)
}

fn re_exported_crates(document: &Value, glob: bool) -> BTreeSet<String> {
    let index = document["index"].as_object();
    index
        .into_iter()
        .flatten()
        .filter(|(_, item)| public(item))
        .filter_map(|(_, item)| match inner(item) {
            Some(("use", target)) if (target["is_glob"] == true) == glob => key(&target["id"]).ok(),
            _ => None,
        })
        .filter(|id| index.is_some_and(|index| !index.contains_key(id)))
        .filter_map(|id| {
            let known = &document["paths"][&id];
            if known["crate_id"] == 0 {
                return None;
            }
            let crate_id = key(&known["crate_id"]).ok()?;
            document["external_crates"][&crate_id]["name"]
                .as_str()
                .or_else(|| known["path"][0].as_str())
                .map(str::to_owned)
        })
        .collect()
}

/// The name of the crate a document documents.
pub(crate) fn crate_name(document: &Value) -> Option<&str> {
    document["index"][&key(&document["root"]).ok()?]["name"].as_str()
}

fn format_version(document: &Value) -> Result<u64> {
    let version = document["format_version"]
        .as_u64()
        .context("rustdoc JSON has no `format_version`")?;
    ensure!(
        FORMAT_VERSIONS.contains(&version),
        "rustdoc JSON format `{version}` is not supported; `rust-public-api` reads formats `{}`–`{}` (rustdoc from `nightly-2026-09-17`). Pin a matching nightly with `inputs.toolchain`",
        FORMAT_VERSIONS.start(),
        FORMAT_VERSIONS.end()
    );
    Ok(version)
}

fn read(document: &Value) -> Result<Document<'_>> {
    let index = document["index"].as_object().context("rustdoc JSON has no index")?;
    let root = key(&document["root"])?;
    let crate_item = index.get(&root).context("rustdoc JSON root is missing")?;
    let name = crate_item["name"].as_str().context("rustdoc JSON crate has no name")?;
    Ok(Document {
        name,
        root,
        index,
        paths: document["paths"].as_object(),
        external_crates: document["external_crates"].as_object(),
        origins: BTreeMap::new(),
    })
}

#[cfg(test)]
pub(crate) mod glob_fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn entities(extraction: &Value) -> Vec<(&str, &str)> {
        extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| (entity["id"].as_str().unwrap(), entity["kind"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn a_glob_re_export_of_another_crate_expands_to_its_items_at_the_facade_paths() {
        let extraction = api(&glob_fixture::facade(), &[glob_fixture::dependency()], ".").unwrap();
        assert_eq!(
            entities(&extraction),
            [
                ("rust:facade", "crate"),
                ("rust:facade::Arg", "re-export"),
                // Both glob- and explicitly re-exported: one entity.
                ("rust:facade::Command", "struct"),
                ("rust:facade::builder", "module"),
                ("rust:facade::builder::Arg", "struct"),
                ("rust:facade::builder::ArgGroup", "struct"),
                ("rust:facade::parse", "function"),
            ]
        );
        let entity = |id: &str| {
            extraction["entities"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entity| entity["id"] == id)
                .unwrap()
        };
        // The facade's own `parse` hides the glob's.
        assert_eq!(entity("rust:facade::parse")["data"]["signature"], "pub fn parse()");
        assert_eq!(entity("rust:facade::Arg")["data"]["contract"]["source"], "facade::builder::Arg");
        // Where the other crate exports each item it brings; their own members are in that crate already.
        let origin = |id: &str| entity(id)["data"]["attributes"].clone();
        assert_eq!(
            origin("rust:facade::Command"),
            json!([{"name": "reexportedFrom", "value": "facade_inner::Command"}])
        );
        assert_eq!(
            origin("rust:facade::builder"),
            json!([{"name": "reexportedFrom", "value": "facade_inner::builder"}])
        );
        assert_eq!(origin("rust:facade::builder::Arg"), Value::Null);
        assert_eq!(origin("rust:facade::parse"), Value::Null);
        assert!(extraction["metadata"].get("limitations").is_none());
    }

    #[test]
    fn a_named_re_export_of_a_loaded_crate_is_its_item_at_the_re_exporting_path() {
        let serve = Dependency {
            document: glob_fixture::serve(),
            names: vec![(0, "facade_serve".to_owned())],
        };
        let extraction = api(&glob_fixture::named_facade(), &[serve], ".").unwrap();
        assert_eq!(
            entities(&extraction),
            [
                ("rust:facade", "crate"),
                ("rust:facade::Limiter", "struct"),
                // `http`'s rustdoc JSON isn't loaded.
                ("rust:facade::Status", "re-export"),
            ]
        );
        let limiter = &extraction["entities"][1];
        assert_eq!(limiter["data"]["signature"], "pub struct Limiter");
        // The sibling's public path, not the private module that defines it.
        assert_eq!(
            limiter["data"]["attributes"],
            json!([{"name": "reexportedFrom", "value": "facade_serve::Limiter"}])
        );
        assert!(extraction["metadata"].get("limitations").is_none());
        assert_eq!(
            named_crates(&glob_fixture::named_facade()),
            BTreeSet::from(["facade_serve".to_owned(), "http".to_owned()])
        );
        assert_eq!(named_crates(&glob_fixture::facade()), BTreeSet::from(["facade_inner".to_owned()]));
    }

    /// A dependency's own re-exports of crates that aren't loaded, which a facade's glob brings, are drawn from the
    /// dependency's `use` items: their sources are the dependency's document, not the facade's.
    #[test]
    fn a_globbed_dependencys_unloaded_re_exports_are_drawn_from_its_own_items() {
        use glob_fixture::*;
        let mut inner = inner();
        inner["index"]["7"] = import(7, "http::Status", "Status", 40, false);
        inner["index"]["8"] = import(8, "tokio", "tokio", 41, true);
        inner["index"]["0"]["inner"]["module"]["items"] = json!([1, 2, 4, 5, 7, 8]);
        inner["paths"]["40"] = json!({"crate_id": 21, "path": ["http", "Status"], "kind": "struct"});
        inner["paths"]["41"] = json!({"crate_id": 22, "path": ["tokio"], "kind": "module"});
        inner["external_crates"] = json!({"21": {"name": "http"}, "22": {"name": "tokio"}});
        let dependency = Dependency {
            document: inner,
            names: vec![(0, "facade_inner".to_owned())],
        };
        let converted = convert(&facade(), &[dependency], ".").unwrap();
        assert_eq!(converted.sources["rust:facade::Status"], (1, "7".to_owned()));
        assert_eq!(converted.sources["rust:facade::*"], (1, "8".to_owned()));
    }

    #[test]
    fn a_glob_re_export_without_the_crates_rustdoc_json_is_a_limitation() {
        let extraction = api(&glob_fixture::facade(), &[], ".").unwrap();
        assert_eq!(
            entities(&extraction),
            [
                ("rust:facade", "crate"),
                ("rust:facade::*", "re-export"),
                ("rust:facade::Command", "re-export"),
                ("rust:facade::parse", "function"),
            ]
        );
        assert_eq!(
            extraction["metadata"]["limitations"],
            json!(["`pub use inner::*` in `facade` is not expanded: no rustdoc JSON for crate `facade_inner`"])
        );
        assert_eq!(glob_crates(&glob_fixture::facade()), BTreeSet::from(["facade_inner".to_owned()]));
        assert!(glob_crates(&glob_fixture::inner()).is_empty());
    }

    #[test]
    fn re_exported_from_names_a_path_to_the_item_itself_as_rust_resolves_it() {
        use glob_fixture::{import, module, unit_struct};
        // The sibling: `pub use inner::*; pub mod inner { pub struct S; } pub struct S;`. Its own `S` hides the
        // glob's, so the facade's `pub use serve::inner::S` is `facade_serve::inner::S`, not `facade_serve::S`.
        let mut serve = glob_fixture::serve();
        for item in [
            module(10, "inner", false, &[11]),
            unit_struct(11, "S"),
            unit_struct(12, "S"),
            import(13, "inner", "inner", 10, true),
        ] {
            let id = item["id"].to_string();
            serve["index"][id] = item;
        }
        serve["index"]["0"]["inner"]["module"]["items"] = json!([13, 10, 12]);
        serve["paths"]["11"] = json!({"crate_id": 0, "path": ["facade_serve", "inner", "S"], "kind": "struct"});
        let mut facade = glob_fixture::named_facade();
        facade["index"]["1"] = import(1, "serve::inner::S", "S", 10, false);
        facade["paths"]["10"] = json!({"crate_id": 20, "path": ["facade_serve", "inner", "S"], "kind": "struct"});
        let serve = Dependency {
            document: serve,
            names: vec![(0, "facade_serve".to_owned())],
        };
        let extraction = api(&facade, &[serve], ".").unwrap();
        let s = extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entity| entity["id"] == "rust:facade::S")
            .unwrap();
        assert_eq!(
            s["data"]["attributes"],
            json!([{"name": "reexportedFrom", "value": "facade_serve::inner::S"}])
        );
        // Resolving the sibling's own exports leaves no limitations of its own.
        assert!(extraction["metadata"].get("limitations").is_none());
    }

    #[test]
    fn a_named_re_export_of_a_loaded_crates_variant_stays_a_re_export() {
        // `pub use serve::Kind::Fast;`: a variant is declared only with its enum.
        let mut facade = glob_fixture::named_facade();
        facade["index"]["1"] = glob_fixture::import(1, "serve::Kind::Fast", "Fast", 10, false);
        facade["paths"]["10"] = json!({"crate_id": 20, "path": ["facade_serve", "Kind", "Fast"], "kind": "variant"});
        let mut serve = glob_fixture::serve();
        serve["index"]["7"] = glob_fixture::item(7, Some("Fast"), json!({"variant": {"kind": "plain", "discriminant": null}}));
        serve["paths"]["7"] = json!({"crate_id": 0, "path": ["facade_serve", "Kind", "Fast"], "kind": "variant"});
        let serve = Dependency {
            document: serve,
            names: vec![(0, "facade_serve".to_owned())],
        };
        let extraction = api(&facade, &[serve], ".").unwrap();
        assert!(entities(&extraction).contains(&("rust:facade::Fast", "re-export")));
        assert_eq!(extraction["entities"][1]["data"]["contract"]["source"], "serve::Kind::Fast");
    }

    /// Adds `items` to the facade's index, and `children` to its root module.
    fn extend(facade: &mut Value, children: &[u64], items: Vec<Value>) {
        for item in items {
            let id = item["id"].to_string();
            facade["index"][id] = item;
        }
        let root = facade["index"]["0"]["inner"]["module"]["items"].as_array_mut().unwrap();
        root.extend(children.iter().map(|child| json!(child)));
    }

    #[test]
    fn every_module_a_glob_reaches_exports_it_and_names_two_globs_bring_are_limitations() {
        use glob_fixture::{import, module, unit_struct};
        let mut facade = glob_fixture::facade();
        // `pub mod prelude { pub use inner::*; }`, and `mod extra { pub struct Arg; } pub use extra::*;`.
        let mut extra = module(22, "extra", false, &[23]);
        extra["visibility"] = json!("default");
        extend(
            &mut facade,
            &[20, 22, 24],
            vec![
                module(20, "prelude", false, &[21]),
                import(21, "inner", "inner", 10, true),
                extra,
                unit_struct(23, "Arg"),
                import(24, "extra", "extra", 22, true),
            ],
        );
        let extraction = api(&facade, &[glob_fixture::dependency()], ".").unwrap();
        let found = entities(&extraction);
        for expected in [
            ("rust:facade::builder::Arg", "struct"),
            ("rust:facade::prelude", "module"),
            ("rust:facade::prelude::Arg", "re-export"),
            ("rust:facade::prelude::Command", "re-export"),
            ("rust:facade::prelude::builder", "re-export"),
            // Not hidden in `prelude`, which declares no `parse` of its own.
            ("rust:facade::prelude::parse", "function"),
        ] {
            assert!(found.contains(&expected), "{expected:?} in {found:#?}");
        }
        assert!(!found.iter().any(|(id, _)| *id == "rust:facade::Arg"));
        assert_eq!(
            extraction["metadata"]["limitations"],
            json!(["`facade::Arg` is not shown: glob re-exports bring more than one item named `Arg`"])
        );
    }

    #[test]
    fn a_glob_import_is_hidden_only_in_the_namespaces_the_module_names() {
        let mut facade = glob_fixture::facade();
        // `pub fn builder()` is a value; the glob's `builder` module, a type, stays importable but would share its ID.
        extend(&mut facade, &[30], vec![glob_fixture::function(30, "builder", json!([]))]);
        let extraction = api(&facade, &[glob_fixture::dependency()], ".").unwrap();
        assert!(entities(&extraction).contains(&("rust:facade::builder", "function")));
        assert_eq!(
            extraction["metadata"]["limitations"],
            json!(["`facade::builder` from a glob re-export is not shown: the module's own `builder`, in another namespace, has its ID"])
        );
    }
}
