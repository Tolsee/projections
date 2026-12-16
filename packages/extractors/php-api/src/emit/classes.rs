//! A class, interface, trait or enum, and which of its members are API.

use super::text::*;
use super::*;
use crate::constants::*;
use crate::parse::*;
use serde_json::json;

impl Api {
    pub(super) fn class(&mut self, class: &ClassLike, name: &str, container: Option<&str>, path: &str) {
        let declared = &class.declared;
        let mut header = Vec::new();
        if class.modifiers.final_ {
            header.push("final".to_owned());
        }
        if class.modifiers.abstract_ {
            header.push("abstract".to_owned());
        }
        if class.modifiers.readonly {
            header.push("readonly".to_owned());
        }
        header.push(class.kind.keyword().to_owned());
        let mut signature = header.join(" ") + " " + &declared.name;
        if let Some(backing) = &class.backing {
            signature.push_str(&format!(": {backing}"));
        }
        if !class.extends.is_empty() {
            signature.push_str(&format!(" extends {}", class.extends.join(", ")));
        }
        if !class.implements.is_empty() {
            signature.push_str(&format!(" implements {}", class.implements.join(", ")));
        }
        if !class.traits.is_empty() {
            signature.push_str(&format!("\n{INDENT}use {};", class.traits.join(", ")));
        }
        let (kind, declaration) = match class.kind {
            ClassKind::Class | ClassKind::Trait => ("class", "class"),
            ClassKind::Interface => ("interface", "interface"),
            ClassKind::Enum => ("enum", "enum"),
        };
        let mut contract = contract(declaration, class.kind.keyword(), Visibility::Public, declared);
        if class.modifiers.abstract_ {
            contract.insert("abstract".into(), json!(true));
        }
        // Nothing extends a final class or an enum.
        let sealed = class.modifiers.final_ || class.kind == ClassKind::Enum;
        if sealed {
            contract.insert("sealed".into(), json!(true));
        }
        if let Some(backing) = &class.backing {
            contract.insert("underlying".into(), json!(backing));
        }
        let supertypes: Vec<Value> = class
            .extends
            .iter()
            .map(|base| json!({"relation": "extends", "type": base}))
            .chain(
                class
                    .implements
                    .iter()
                    .map(|interface| json!({"relation": "implements", "type": interface})),
            )
            .collect();
        if !supertypes.is_empty() {
            contract.insert("supertypes".into(), json!(supertypes));
        }
        if !class.traits.is_empty() {
            native(&mut contract, "traits", json!(class.traits));
        }
        if class.modifiers.readonly {
            native(&mut contract, "readonly", json!(true));
        }
        let id = format!("{ID_PREFIX}{name}");
        let data = Self::data(signature, contract, declared);
        if !self.add(id.clone(), kind, data, Place { path, line: declared.line }, container) {
            return;
        }
        for member in &class.members {
            self.member(class, member, &id, path, sealed);
        }
    }

    /// Whether a member with `visibility` and `declared` is API: public, or protected in a class that can be extended,
    /// and not `@internal`. A final class's protected members can't be reached from outside it.
    pub(super) fn reachable(visibility: Visibility, declared: &Declared, sealed: bool) -> bool {
        !declared.doc.internal
            && match visibility {
                Visibility::Public => true,
                Visibility::Protected => !sealed,
                Visibility::Private => false,
            }
    }

    pub(super) fn member(&mut self, class: &ClassLike, member: &Member, class_id: &str, path: &str, sealed: bool) {
        match member {
            Member::Method(method) => self.method(class, method, class_id, path, sealed),
            Member::Property(property) => self.property(class, property, class_id, path, sealed),
            Member::Constant(constant) => self.constant(class, constant, class_id, path, sealed),
            Member::Case(case) => self.case(case, class_id, path),
        }
    }
}
