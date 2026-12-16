//! A class's members: methods, constants, enum cases and properties.

use super::text::*;
use super::*;
use crate::constants::*;
use crate::parse::*;
use serde_json::json;

impl Api {
    pub(super) fn method(&mut self, class: &ClassLike, method: &Method, class_id: &str, path: &str, sealed: bool) {
        let interface = class.kind == ClassKind::Interface;
        let declared = &method.declared;
        if !Self::reachable(method.modifiers.visibility(), declared, sealed) {
            return;
        }
        let callable = &method.callable;
        let constructor = declared.name.eq_ignore_ascii_case(CONSTRUCTOR);
        let reference = if callable.by_reference { "&" } else { "" };
        let signature = format!(
            "{} function {reference}{}{}",
            modifier_text(&method.modifiers, interface),
            declared.name,
            callable_text(callable)
        );
        let declaration = if constructor { "constructor" } else { "method" };
        let mut contract = contract(declaration, "method", method.modifiers.visibility(), declared);
        if method.modifiers.static_ {
            contract.insert("static".into(), json!(true));
        }
        if method.modifiers.abstract_ || interface {
            contract.insert("abstract".into(), json!(true));
        }
        if method.modifiers.final_ {
            contract.insert("sealed".into(), json!(true));
        }
        contract.insert("signatures".into(), json!([signature_fact(callable, constructor)]));
        let data = Self::data(signature, contract, declared);
        let place = Place { path, line: declared.line };
        self.add(format!("{class_id}::{}()", declared.name), "method", data, place, Some(class_id));
    }

    pub(super) fn constant(&mut self, class: &ClassLike, constant: &Constant, class_id: &str, path: &str, sealed: bool) {
        let interface = class.kind == ClassKind::Interface;
        let declared = &constant.declared;
        if !Self::reachable(constant.modifiers.visibility(), declared, sealed) {
            return;
        }
        let written_type = constant
            .written_type
            .as_deref()
            .map(|written| format!("{written} "))
            .unwrap_or_default();
        let signature = format!(
            "{} const {written_type}{} = {}",
            modifier_text(&constant.modifiers, interface),
            declared.name,
            constant.value
        );
        let mut contract = contract("constant", "class constant", constant.modifiers.visibility(), declared);
        contract.insert("readonly".into(), json!(true));
        if constant.modifiers.final_ {
            contract.insert("sealed".into(), json!(true));
        }
        if let Some(written) = &constant.written_type {
            contract.insert("type".into(), json!({"text": written}));
        }
        contract.insert("value".into(), json!(constant.value));
        let data = Self::data(signature, contract, declared);
        let place = Place { path, line: declared.line };
        self.add(format!("{class_id}::{}", declared.name), "constant", data, place, Some(class_id));
    }

    pub(super) fn case(&mut self, case: &Case, class_id: &str, path: &str) {
        let declared = &case.declared;
        if declared.doc.internal {
            return;
        }
        let signature = match &case.value {
            Some(value) => format!("case {} = {value}", declared.name),
            None => format!("case {}", declared.name),
        };
        let mut contract = contract("variant", "case", Visibility::Public, declared);
        contract.insert("readonly".into(), json!(true));
        if let Some(value) = &case.value {
            contract.insert("value".into(), json!(value));
        }
        let data = Self::data(signature, contract, declared);
        let place = Place { path, line: declared.line };
        self.add(format!("{class_id}::{}", declared.name), "member", data, place, Some(class_id));
    }

    pub(super) fn property(&mut self, class: &ClassLike, property: &Property, class_id: &str, path: &str, sealed: bool) {
        let declared = &property.declared;
        let visibility = property.modifiers.visibility();
        if !Self::reachable(visibility, declared, sealed) {
            return;
        }
        let mut modifiers = property.modifiers;
        // A readonly class's properties are all readonly.
        let readonly = modifiers.readonly || class.modifiers.readonly;
        modifiers.readonly = modifiers.readonly && !class.modifiers.readonly;
        let mut signature = modifier_text(&modifiers, class.kind == ClassKind::Interface);
        if let Some(written) = &property.written_type {
            signature.push(' ');
            signature.push_str(written);
        }
        signature.push_str(&format!(" ${}", declared.name));
        if let Some(default) = &property.default {
            signature.push_str(&format!(" = {default}"));
        }
        if let Some(hooks) = &property.hooks {
            let hooks: Vec<String> = hooks.iter().map(|hook| format!("{hook};")).collect();
            signature.push_str(&format!(" {{ {} }}", hooks.join(" ")));
        }
        let mut contract = contract("property", "property", visibility, declared);
        if let Some(written) = &property.written_type {
            contract.insert("type".into(), json!({"text": written}));
        }
        if modifiers.static_ {
            contract.insert("static".into(), json!(true));
        }
        if readonly {
            contract.insert("readonly".into(), json!(true));
        }
        if modifiers.abstract_ || class.kind == ClassKind::Interface {
            contract.insert("abstract".into(), json!(true));
        }
        if modifiers.final_ {
            contract.insert("sealed".into(), json!(true));
        }
        contract.insert(
            "access".into(),
            access(visibility, modifiers.set, readonly, property.hooks.as_deref()),
        );
        if property.promoted {
            native(&mut contract, "promoted", json!(true));
        }
        let data = Self::data(signature, contract, declared);
        let place = Place { path, line: declared.line };
        self.add(format!("{class_id}::${}", declared.name), "property", data, place, Some(class_id));
    }
}
