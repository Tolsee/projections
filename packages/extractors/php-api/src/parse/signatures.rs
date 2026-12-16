//! What members and functions declare: modifiers, parameters, return types and property hooks.

use super::*;
use crate::lex::{Kind, Token};
use crate::print::{expression, type_text};
use anyhow::{Result, bail};

impl<'a> Parser<'a> {
    /// The hooks a property declares (`{ get => …; set { … } }`), by name in order: `get`, `set`.
    pub(super) fn hooks(&mut self) -> Result<Vec<String>> {
        let inner = self.group()?;
        let mut found = Vec::new();
        let mut depth = 0usize;
        let mut expects_hook = true;
        for token in inner {
            if token.kind == Kind::Symbol && OPENERS.contains(&token.text.as_str()) {
                depth += 1;
                continue;
            }
            if token.kind == Kind::Symbol && CLOSERS.contains(&token.text.as_str()) {
                depth = depth.saturating_sub(1);
                expects_hook = depth == 0;
                continue;
            }
            if depth > 0 {
                continue;
            }
            if token.is(";") {
                expects_hook = true;
            } else if expects_hook && (token.is("get") || token.is("set")) {
                found.push(token.text.to_ascii_lowercase());
                expects_hook = false;
            } else if !(token.is("final") || token.is("&")) {
                expects_hook = false;
            }
        }
        Ok(found)
    }

    pub(super) fn member_modifiers(&mut self) -> Modifiers {
        let mut modifiers = Modifiers::default();
        loop {
            if let Some(visibility) = Visibility::named(self.peek(0)) {
                if self.peek(1).is_some_and(|token| token.is("("))
                    && self.peek(2).is_some_and(|token| token.is("set"))
                    && self.peek(3).is_some_and(|token| token.is(")"))
                {
                    modifiers.set = Some(visibility);
                    self.i += 4;
                    continue;
                }
                modifiers.visibility = Some(visibility);
            } else if self.at("static") {
                modifiers.static_ = true;
            } else if self.at("abstract") {
                modifiers.abstract_ = true;
            } else if self.at("final") {
                modifiers.final_ = true;
            } else if self.at("readonly") {
                modifiers.readonly = true;
            } else if self.at("var") {
                modifiers.visibility = Some(Visibility::Public);
            } else {
                return modifiers;
            }
            self.i += 1;
        }
    }

    /// A function's or method's parameters and return type, from its `(`.
    pub(super) fn callable(&mut self, by_reference: bool) -> Result<Callable> {
        let inner = self.group()?;
        let mut parameters = Vec::new();
        for part in split(inner) {
            if !part.is_empty() {
                parameters.push(parameter(part)?);
            }
        }
        let returns = if self.eat(":") {
            Some(type_text(self.until(&["{", ";", "=>"])?))
        } else {
            None
        };
        Ok(Callable {
            by_reference,
            parameters,
            returns,
        })
    }
}

/// One parameter's tokens: attributes, promotion modifiers, type, `&`, `...`, the variable and its default.
pub(super) fn parameter(tokens: &[Token]) -> Result<Parameter> {
    let mut parser = Parser {
        tokens,
        i: 0,
        namespace: String::new(),
        found: Vec::new(),
    };
    let attributes = parser.attributes()?;
    let modifiers = parser.member_modifiers();
    let promotion = (modifiers.visibility.is_some() || modifiers.readonly || modifiers.set.is_some()).then_some(modifiers);
    let type_start = parser.i;
    while let Some(token) = parser.peek(0) {
        let reference = token.is("&") && parser.peek(1).is_some_and(|next| next.kind == Kind::Variable || next.is("..."));
        if token.kind == Kind::Variable || token.is("...") || reference {
            break;
        }
        parser.i += 1;
    }
    let written_type = &tokens[type_start..parser.i];
    let by_reference = parser.eat("&");
    let variadic = parser.eat("...");
    let variable = match parser.peek(0) {
        Some(token) if token.kind == Kind::Variable => token,
        _ => bail!("line {}: a parameter has no name", tokens[0].line),
    };
    parser.i += 1;
    let default = if parser.eat("=") {
        Some(expression(&tokens[parser.i..]))
    } else {
        None
    };
    Ok(Parameter {
        name: variable.text.clone(),
        line: variable.line,
        written_type: (!written_type.is_empty()).then(|| type_text(written_type)),
        default,
        by_reference,
        variadic,
        attributes,
        promotion,
        doc: Doc::read(tokens.iter().rev().find_map(|token| token.doc.as_deref())),
    })
}
