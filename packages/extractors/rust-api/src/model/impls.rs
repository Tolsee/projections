//! Implementations: inherent methods and associated constants, and trait implementations.

use super::builder::Builder;
use super::contract::{api_contract, type_ref};
use super::function::function;
use super::generics::generics;
use super::rustdoc::{inner, key, public};
use super::types::{path, ty};
use anyhow::Result;
use serde_json::{Value, json};

/// Auto traits whose implementations are part of a type's API.
const AUTO_TRAITS: [&str; 5] = ["Send", "Sync", "Unpin", "UnwindSafe", "RefUnwindSafe"];

/// Compiler-internal marker traits that derives implement.
const INTERNAL_TRAITS: [&str; 3] = ["StructuralPartialEq", "Freeze", "UnsafeUnpin"];

/// The standard library's fundamental types, by the paths that define them:
/// rustdoc lists an implementation for `Box<T>` or `Pin<T>` under `T`, as it
/// lists one for `&T`. Another crate's `Box` is an ordinary type.
const FUNDAMENTAL_TYPES: [[&str; 3]; 2] = [["alloc", "boxed", "Box"], ["core", "pin", "Pin"]];

impl Builder<'_> {
    /// Inherent methods and associated constants, and trait implementations, of
    /// the type that is item `own` and entity `parent`.
    pub(super) fn impls(&mut self, parent: &str, own: &Value, value: &Value) -> Result<()> {
        let own = key(own)?;
        for implementation in value["impls"].as_array().into_iter().flatten() {
            let implementation = key(implementation)?;
            let Some(item) = self.item(&implementation) else {
                continue;
            };
            let Some(("impl", block)) = inner(item) else {
                continue;
            };
            if !block["blanket_impl"].is_null() {
                continue;
            }
            if block["trait"].is_null() {
                self.inherent(parent, block)?;
            } else if self.home(block).is_some_and(|home| home == own) {
                self.trait_impl(parent, &own, item, block);
            }
        }
        Ok(())
    }

    /// The crate type a trait implementation is listed under: the type that
    /// implements it, or, when that's a foreign type, the first crate type among
    /// the trait's arguments (`Limiter` for `impl From<Limiter> for String`).
    /// rustdoc lists an implementation under each of those types, so without this
    /// `impl From<Router> for Nested` would be `Router`'s too. A blanket
    /// implementation (`impl<T> Trait<Router> for T`) has none.
    fn home(&self, block: &Value) -> Option<String> {
        if self.blanket(&block["for"]) {
            return None;
        }
        self.crate_type(&block["for"], true).or_else(|| {
            block["trait"]["args"]["angle_bracketed"]["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|argument| argument.get("type"))
                .find_map(|argument| self.crate_type(argument, false))
        })
    }

    /// Whether `ty` is a generic type parameter, through references and the
    /// standard library's fundamental types: what a blanket implementation is
    /// for (`T`, `&T`, `Box<T>`, `Pin<&T>`).
    fn blanket(&self, ty: &Value) -> bool {
        if let Some(reference) = ty.get("borrowed_ref") {
            return self.blanket(&reference["type"]);
        }
        ty.get("generic").is_some() || self.fundamental(ty).is_some_and(|wrapped| self.blanket(wrapped))
    }

    /// The crate type `ty` is, through references and, if `fundamental`, the
    /// standard library's fundamental types, as rustdoc finds it.
    fn crate_type(&self, ty: &Value, fundamental: bool) -> Option<String> {
        if let Some(reference) = ty.get("borrowed_ref") {
            return self.crate_type(&reference["type"], fundamental);
        }
        let id = key(&ty.get("resolved_path")?["id"]).ok()?;
        if let Some(item) = self.item(&id).filter(|item| item["crate_id"] == 0) {
            return matches!(inner(item), Some(("struct" | "enum" | "union", _))).then_some(id);
        }
        let wrapped = self.fundamental(ty).filter(|_| fundamental)?;
        self.crate_type(wrapped, fundamental)
    }

    /// The type a standard `Box` or `Pin` wraps, when `ty` is one.
    fn fundamental<'v>(&self, ty: &'v Value) -> Option<&'v Value> {
        let resolved = ty.get("resolved_path")?;
        let defined = &self.paths()?.get(&key(&resolved["id"]).ok()?)?["path"];
        if !FUNDAMENTAL_TYPES.iter().any(|path| defined == &json!(path)) {
            return None;
        }
        resolved["args"]["angle_bracketed"]["args"]
            .as_array()?
            .iter()
            .find_map(|argument| argument.get("type"))
    }

    fn inherent(&mut self, parent: &str, block: &Value) -> Result<()> {
        for member in block["items"].as_array().into_iter().flatten() {
            let member = key(member)?;
            let Some(member) = self.item(&member) else {
                continue;
            };
            if !public(member) {
                continue;
            }
            let member_name = member["name"].as_str().unwrap_or_default();
            let id = format!("{parent}::{member_name}");
            match inner(member) {
                Some(("function", function_value)) => {
                    let (signature, contract) = function(member_name, member, function_value, "pub ", "method", self);
                    self.entity(&id, "method", member_name, signature, contract, member);
                }
                Some(("assoc_const", associated)) => {
                    let const_type = ty(&associated["type"], self);
                    let shown = associated["value"].as_str().unwrap_or("_");
                    self.entity(
                        &id,
                        "constant",
                        member_name,
                        format!("pub const {member_name}: {const_type} = {shown}"),
                        api_contract("constant", "constant", json!({"type": type_ref(&const_type), "value": shown})),
                        member,
                    );
                }
                _ => continue,
            }
            self.contains(parent, &id);
        }
        Ok(())
    }

    /// A trait implementation listed under `parent`, the entity of item `own`.
    /// Its ID is `parent: Trait` when `own` implements the trait itself, and
    /// names the implementing type otherwise (`&Limiter`, `Box<Limiter>`, a
    /// foreign type), so two implementations never share one.
    fn trait_impl(&mut self, parent: &str, own: &str, item: &Value, block: &Value) {
        let trait_path = &block["trait"];
        let trait_name = trait_path["path"].as_str().unwrap_or_default();
        let last = trait_name.rsplit("::").next().unwrap_or(trait_name);
        let synthetic = block["is_synthetic"] == true;
        if INTERNAL_TRAITS.contains(&last) || (synthetic && !AUTO_TRAITS.contains(&last)) {
            return;
        }
        let negative = block["is_negative"] == true;
        // A synthetic `!Send` only restates that the `Send` implementation is gone.
        if negative && synthetic {
            return;
        }
        let implemented = format!("{}{}", if negative { "!" } else { "" }, path(trait_path, self));
        let generics = generics(&block["generics"], self);
        let for_type = ty(&block["for"], self);
        let itself = key(&block["for"]["resolved_path"]["id"]).is_ok_and(|id| id == own);
        let implementation = if itself {
            implemented.clone()
        } else {
            format!("{implemented} for {for_type}")
        };
        let id = format!("{parent}: {implementation}");
        let signature = format!(
            "{}impl{} {implemented} for {for_type}{}",
            if block["is_unsafe"] == true { "unsafe " } else { "" },
            generics.params(),
            generics.clauses()
        );
        let contract = api_contract(
            "implementation",
            "impl",
            json!({"type": type_ref(&for_type), "supertypes": [{"relation": "implements", "type": implemented}],
                "typeParameters": generics.type_parameters(),
                "native": {"synthetic": synthetic, "where": generics.clauses}}),
        );
        let label = format!("impl {implementation}");
        self.entity(&id, "impl", &label, signature, contract, item);
        self.contains(parent, &id);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{api, glob_fixture};
    use serde_json::{Value, json};

    #[test]
    fn a_trait_implementation_is_listed_once_under_the_type_that_implements_it() {
        use glob_fixture::{document, item, module};
        // As rustdoc writes `tests/fixtures/impl-targets`: it lists each implementation under every crate type
        // among its trait's arguments, as well as under the type that implements it.
        let path = |name: &str, id: u64, args: Value| json!({"path": name, "id": id, "args": args});
        let of_s = json!({"angle_bracketed": {"args": [{"type": {"generic": "S"}}], "constraints": []}});
        let router = json!({"resolved_path": path("Router", 1, of_s.clone())});
        let nested = json!({"resolved_path": path("Nested", 2, of_s.clone())});
        let argument = |ty: &Value| json!({"angle_bracketed": {"args": [{"type": ty}], "constraints": []}});
        let generics = json!({"params": [{"name": "S", "kind": {"type": {"bounds": [], "default": null, "is_synthetic": false}}}],
            "where_predicates": []});
        let implementation = |id: u64, trait_: Value, for_: Value, synthetic: bool| {
            item(
                id,
                None,
                json!({"impl": {"is_unsafe": false, "generics": generics, "trait": trait_, "for": for_, "items": [],
                    "is_negative": false, "is_synthetic": synthetic, "blanket_impl": null}}),
            )
        };
        let structure = |id: u64, name: &str, impls: &[u64]| {
            item(
                id,
                Some(name),
                json!({"struct": {"kind": {"plain": {"fields": [], "has_stripped_fields": true}}, "generics": generics, "impls": impls}}),
            )
        };
        let from_router = path("From", 25, argument(&router));
        let document = document(
            0,
            vec![
                module(0, "routes", true, &[1, 2]),
                structure(1, "Router", &[4, 45, 48, 52, 59, 61, 62, 63, 64]),
                structure(2, "Nested", &[45, 61, 62]),
                implementation(4, path("Send", 5, Value::Null), router.clone(), true),
                // `impl<S> From<Router<S>> for Nested<S>`: `Nested`'s, not `Router`'s.
                implementation(45, from_router.clone(), nested.clone(), false),
                // A blanket implementation, `impl<T: Clone, S> Mount<Router<S>> for T`, is no type's.
                implementation(48, path("Mount", 50, argument(&router)), json!({"generic": "T"}), false),
                // For the foreign `String`: listed under the crate type it names.
                implementation(52, from_router, json!({"resolved_path": path("String", 53, Value::Null)}), false),
                implementation(
                    59,
                    path("IntoIterator", 58, Value::Null),
                    json!({"borrowed_ref": {"lifetime": "'a", "is_mutable": false, "type": router.clone()}}),
                    false,
                ),
                // For `Box<Router<S>>`, which is `Router`'s as `&Router<S>` is, not `Nested`'s.
                implementation(
                    61,
                    path("Mount", 50, argument(&nested)),
                    json!({"resolved_path": path("Box", 70, argument(&router))}),
                    false,
                ),
                // For a dependency's own `Box<Router<S>>`, an ordinary foreign type: `Nested`'s, the type its
                // trait names.
                implementation(
                    62,
                    path("Mount", 50, argument(&nested)),
                    json!({"resolved_path": path("Box", 71, argument(&router))}),
                    false,
                ),
                // Blanket implementations through the standard wrappers: `impl<T, S> Mount<Router<S>> for Box<T>`
                // and `for Pin<&T>`.
                implementation(
                    63,
                    path("Mount", 50, argument(&router)),
                    json!({"resolved_path": path("Box", 70, argument(&json!({"generic": "T"})))}),
                    false,
                ),
                implementation(
                    64,
                    path("Mount", 50, argument(&router)),
                    json!({"resolved_path": path("Pin", 72, argument(&json!({"borrowed_ref":
                        {"lifetime": "'a", "is_mutable": false, "type": {"generic": "T"}}})))}),
                    false,
                ),
            ],
            json!({
                "0": {"crate_id": 0, "path": ["routes"], "kind": "module"},
                "1": {"crate_id": 0, "path": ["routes", "Router"], "kind": "struct"},
                "2": {"crate_id": 0, "path": ["routes", "Nested"], "kind": "struct"},
                "5": {"crate_id": 1, "path": ["core", "marker", "Send"], "kind": "trait"},
                "25": {"crate_id": 1, "path": ["core", "convert", "From"], "kind": "trait"},
                "50": {"crate_id": 0, "path": ["routes", "Mount"], "kind": "trait"},
                "53": {"crate_id": 2, "path": ["alloc", "string", "String"], "kind": "struct"},
                "58": {"crate_id": 1, "path": ["core", "iter", "traits", "collect", "IntoIterator"], "kind": "trait"},
                "70": {"crate_id": 2, "path": ["alloc", "boxed", "Box"], "kind": "struct"},
                "71": {"crate_id": 3, "path": ["widgets", "Box"], "kind": "struct"},
                "72": {"crate_id": 1, "path": ["core", "pin", "Pin"], "kind": "struct"}
            }),
            json!({"1": {"name": "core"}, "2": {"name": "alloc"}, "3": {"name": "widgets"}}),
        );
        let extraction = api(&document, &[], ".").unwrap();
        let implementations: Vec<(&str, &str, &str)> = extraction["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entity| entity["kind"] == "impl")
            .map(|entity| {
                let label = entity["label"].as_str().unwrap();
                (entity["id"].as_str().unwrap(), label, entity["data"]["signature"].as_str().unwrap())
            })
            .collect();
        assert_eq!(
            implementations,
            [
                (
                    "rust:routes::Nested: From<Router<S>>",
                    "impl From<Router<S>>",
                    "impl<S> From<Router<S>> for Nested<S>"
                ),
                (
                    "rust:routes::Nested: Mount<Nested<S>> for Box<Router<S>>",
                    "impl Mount<Nested<S>> for Box<Router<S>>",
                    "impl<S> Mount<Nested<S>> for Box<Router<S>>"
                ),
                (
                    "rust:routes::Router: From<Router<S>> for String",
                    "impl From<Router<S>> for String",
                    "impl<S> From<Router<S>> for String"
                ),
                (
                    "rust:routes::Router: IntoIterator for &'a Router<S>",
                    "impl IntoIterator for &'a Router<S>",
                    "impl<S> IntoIterator for &'a Router<S>"
                ),
                (
                    "rust:routes::Router: Mount<Nested<S>> for Box<Router<S>>",
                    "impl Mount<Nested<S>> for Box<Router<S>>",
                    "impl<S> Mount<Nested<S>> for Box<Router<S>>"
                ),
                ("rust:routes::Router: Send", "impl Send", "impl<S> Send for Router<S>"),
            ]
        );
        let contained: Vec<(&str, &str)> = extraction["relationships"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|relationship| relationship["to"].as_str().unwrap().contains(": "))
            .map(|relationship| (relationship["from"].as_str().unwrap(), relationship["to"].as_str().unwrap()))
            .collect();
        assert_eq!(contained.len(), implementations.len(), "{contained:#?}");
        assert!(contained.contains(&("rust:routes::Nested", "rust:routes::Nested: From<Router<S>>")));
    }
}
