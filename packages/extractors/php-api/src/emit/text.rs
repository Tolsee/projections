//! How declarations are written: their signatures' parts, contract facts and deprecation.

use crate::constants::*;
use crate::parse::*;
use serde_json::{Map, Value, json};

/// Whether an attribute is PHP's `#[\Deprecated]`, written with or without its namespace.
pub(super) fn deprecation_attribute(attribute: &str) -> bool {
    let name = attribute.trim_start_matches("#[").trim_end_matches(']');
    let name = name.split('(').next().unwrap_or_default().trim_start_matches('\\');
    name == "Deprecated"
}

/// Why a declaration is deprecated, in words: its doc comment's `@deprecated` text, else the `#[\Deprecated]`
/// attribute's message, else `yes`; `None` when it isn't deprecated.
pub(super) fn deprecation(declared: &Declared) -> Option<String> {
    let attribute = declared.attributes.iter().find(|attribute| deprecation_attribute(attribute));
    let message = attribute.and_then(|attribute| message(attribute));
    match (&declared.doc.deprecated, message) {
        (Some(text), _) if !text.is_empty() => Some(text.clone()),
        (_, Some(message)) if !message.is_empty() => Some(message),
        (None, None) if attribute.is_none() => None,
        _ => Some("yes".to_owned()),
    }
}

/// A `#[\Deprecated]` attribute's message: its first argument, or its `message:` one, when it is a string literal
/// (`#[\Deprecated('Use post()', since: '2.0')]` says `Use post()`), without its quotes.
fn message(attribute: &str) -> Option<String> {
    let inner = attribute.strip_prefix("#[")?.strip_suffix(']')?;
    let (_, arguments) = inner.split_once('(')?;
    let arguments = arguments.strip_suffix(')')?.trim();
    let literal = match arguments.find("message:") {
        Some(at) if !arguments.starts_with(['\'', '"']) => arguments[at + "message:".len()..].trim_start(),
        _ => arguments,
    };
    let quote = literal.chars().next().filter(|quote| *quote == '\'' || *quote == '"')?;
    let rest = &literal[1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_owned())
}

/// The `contract` every declaration starts from, with the facts its `declared` part gives.
pub(super) fn contract(declaration: &str, term: &str, visibility: Visibility, declared: &Declared) -> Map<String, Value> {
    let mut contract = Map::new();
    contract.insert("declaration".into(), json!(declaration));
    contract.insert("term".into(), json!(term));
    contract.insert("visibility".into(), json!(visibility.keyword()));
    if !declared.attributes.is_empty() {
        contract.insert("attributes".into(), json!(declared.attributes));
    }
    if declared.doc.api {
        contract.insert("native".into(), json!({"api": true}));
    }
    contract
}

/// Sets `native.<key>` in `contract`.
pub(super) fn native(contract: &mut Map<String, Value>, key: &str, value: Value) {
    let entry = contract.entry("native").or_insert_with(|| json!({}));
    entry[key] = value;
}

/// The parameter as a signature writes it: `public readonly ?Entry &...$entries = null`.
pub(super) fn parameter_text(parameter: &Parameter) -> String {
    let mut parts = Vec::new();
    if let Some(promotion) = &parameter.promotion {
        parts.push(modifier_text(promotion, false));
    }
    if let Some(written) = &parameter.written_type {
        parts.push(written.clone());
    }
    let mut variable = String::new();
    if parameter.by_reference {
        variable.push('&');
    }
    if parameter.variadic {
        variable.push_str("...");
    }
    variable.push('$');
    variable.push_str(&parameter.name);
    parts.push(variable);
    if let Some(default) = &parameter.default {
        parts.push(format!("= {default}"));
    }
    parts.retain(|part| !part.is_empty());
    parts.join(" ")
}

/// A member's modifiers as PSR-12 orders them: `final`/`abstract`, the visibility and its `(set)` side, `static`,
/// `readonly`. `abstract` is left out for an interface's members, which are all abstract.
pub(super) fn modifier_text(modifiers: &Modifiers, interface: bool) -> String {
    let mut parts = Vec::new();
    if modifiers.final_ {
        parts.push("final".to_owned());
    }
    if modifiers.abstract_ && !interface {
        parts.push("abstract".to_owned());
    }
    if modifiers.visibility.is_some() || modifiers.set.is_none() {
        parts.push(modifiers.visibility().keyword().to_owned());
    }
    if let Some(set) = modifiers.set {
        parts.push(format!("{}(set)", set.keyword()));
    }
    if modifiers.static_ {
        parts.push("static".to_owned());
    }
    if modifiers.readonly {
        parts.push("readonly".to_owned());
    }
    parts.join(" ")
}

/// A callable's parameters and return type as a signature writes them: `(string $key, int $limit = 10): array`.
pub(super) fn callable_text(callable: &Callable) -> String {
    let parameters: Vec<String> = callable.parameters.iter().map(parameter_text).collect();
    let mut written = format!("({})", parameters.join(", "));
    if let Some(returns) = &callable.returns {
        written.push_str(": ");
        written.push_str(returns);
    }
    written
}

/// A callable's `contract.signatures` entry: its parameters and what it returns.
pub(super) fn signature_fact(callable: &Callable, constructor: bool) -> Value {
    let parameters: Vec<Value> = callable
        .parameters
        .iter()
        .map(|parameter| {
            let mut fact = json!({
                "name": parameter.name,
                "type": {"text": parameter.written_type.clone().unwrap_or_default()},
                "optional": parameter.default.is_some() || parameter.variadic,
                "variadic": parameter.variadic,
                "passing": if parameter.by_reference { "ref" } else { "value" },
            });
            if let Some(default) = &parameter.default {
                fact["default"] = json!(default);
            }
            if !parameter.attributes.is_empty() {
                fact["attributes"] = json!(parameter.attributes);
            }
            fact
        })
        .collect();
    let returns = if constructor {
        CONSTRUCTOR_RETURNS.to_owned()
    } else {
        callable.returns.clone().unwrap_or_default()
    };
    json!({"parameters": parameters, "returns": {"text": returns}})
}

/// A property's accessors: read with its visibility; written with its `(set)` visibility, else its own, unless it is
/// readonly or private to write, or declares hooks without a `set` hook.
pub(super) fn access(visibility: Visibility, set: Option<Visibility>, readonly: bool, hooks: Option<&[String]>) -> Value {
    let mut access = json!({"read": visibility.keyword()});
    let write = set.unwrap_or(visibility);
    let settable = hooks.is_none_or(|hooks| hooks.is_empty() || hooks.iter().any(|hook| hook == "set"));
    if !readonly && write != Visibility::Private && settable {
        access["write"] = json!(write.keyword());
    }
    access
}
