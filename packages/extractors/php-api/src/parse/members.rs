//! A class, interface, trait or enum: its header and the members of its body.

use super::*;
use crate::constants::CONSTRUCTOR;
use crate::lex::Kind;
use crate::print::{expression, type_text};
use anyhow::{Result, anyhow};

impl<'a> Parser<'a> {
    pub(super) fn class_like(&mut self, start: usize, attributes: Vec<String>, modifiers: Modifiers) -> Result<()> {
        let keyword = self.name()?;
        let kind = ClassKind::named(&keyword.text.to_ascii_lowercase()).ok_or_else(|| self.error("expected a class"))?;
        let name = self.name()?;
        let declared = self.declared(start, name, attributes);
        let mut class = ClassLike {
            declared,
            kind,
            modifiers,
            ..ClassLike::default()
        };
        if kind == ClassKind::Enum && self.eat(":") {
            class.backing = Some(type_text(self.until(&["implements", "{"])?));
        }
        if self.eat("extends") {
            class.extends = names(self.until(&["implements", "{"])?);
        }
        if self.eat("implements") {
            class.implements = names(self.until(&["{"])?);
        }
        self.expect("{")?;
        self.class_body(&mut class)?;
        self.push(Item::Class(class));
        Ok(())
    }

    pub(super) fn class_body(&mut self, class: &mut ClassLike) -> Result<()> {
        loop {
            let start = self.i;
            let attributes = self.attributes()?;
            if self.eat("}") {
                return Ok(());
            }
            if self.peek(0).is_none() {
                return Err(self.error(&format!("the body of {} is never closed", class.declared.name)));
            }
            if self.eat("use") {
                class.traits.extend(names(self.until(&[";", "{"])?));
                if self.at("{") {
                    self.group()?;
                } else {
                    self.expect(";")?;
                }
                continue;
            }
            if self.at("case") && self.peek(1).is_some_and(|token| token.kind == Kind::Name) {
                self.i += 1;
                let name = self.name()?;
                let declared = self.declared(start, name, attributes);
                let value = if self.eat("=") {
                    Some(expression(self.until(&[";"])?))
                } else {
                    None
                };
                self.expect(";")?;
                class.members.push(Member::Case(Case { declared, value }));
                continue;
            }
            let modifiers = self.member_modifiers();
            if self.eat("const") {
                let line = self.line();
                // A type before the first name types every constant declared with it (`const string A = 'a', B = 'b'`).
                let mut shared_type = None;
                for part in split(self.until(&[";"])?) {
                    let at = part
                        .iter()
                        .position(|token| token.is("="))
                        .ok_or_else(|| anyhow!("line {line}: a constant has no value"))?;
                    let (name, written_type) = part[..at]
                        .split_last()
                        .ok_or_else(|| anyhow!("line {line}: a constant has no name"))?;
                    if !written_type.is_empty() {
                        shared_type = Some(type_text(written_type));
                    }
                    let declared = self.declared(start, name, attributes.clone());
                    class.members.push(Member::Constant(Constant {
                        declared,
                        modifiers,
                        written_type: shared_type.clone(),
                        value: expression(&part[at + 1..]),
                    }));
                }
                self.expect(";")?;
                continue;
            }
            if self.eat("function") {
                let by_reference = self.eat("&");
                let name = self.name()?;
                let declared = self.declared(start, name, attributes);
                let callable = self.callable(by_reference)?;
                if self.at("{") {
                    self.group()?;
                } else {
                    self.expect(";")?;
                }
                let promoted = promoted_properties(&declared, &callable);
                class.members.push(Member::Method(Method {
                    declared,
                    modifiers,
                    callable,
                }));
                class.members.extend(promoted.into_iter().map(Member::Property));
                continue;
            }
            self.properties(start, attributes, modifiers, class)?;
        }
    }

    /// One or more properties declared together (`public int $a = 1, $b;`), or one with hooks.
    pub(super) fn properties(&mut self, start: usize, attributes: Vec<String>, modifiers: Modifiers, class: &mut ClassLike) -> Result<()> {
        let type_start = self.i;
        while self
            .peek(0)
            .is_some_and(|token| token.kind != Kind::Variable && !token.is(";") && !token.is("}"))
        {
            self.i += 1;
        }
        let written_type = &self.tokens[type_start..self.i];
        loop {
            let Some(variable) = self.peek(0).filter(|token| token.kind == Kind::Variable) else {
                return Err(self.error("expected a property, method, constant or trait"));
            };
            self.i += 1;
            let declared = self.declared(start, variable, attributes.clone());
            let default = if self.eat("=") {
                Some(expression(self.until(&[",", ";", "{"])?))
            } else {
                None
            };
            let hooks = if self.at("{") { Some(self.hooks()?) } else { None };
            class.members.push(Member::Property(Property {
                declared,
                modifiers,
                written_type: (!written_type.is_empty()).then(|| type_text(written_type)),
                default,
                hooks,
                promoted: false,
            }));
            if self.eat(",") {
                continue;
            }
            if !self.peek(0).is_some_and(|token| token.kind == Kind::Variable) {
                self.eat(";");
                return Ok(());
            }
        }
    }
}

/// The properties a constructor's promoted parameters declare (`public function __construct(public readonly string
/// $id)`), each a member of its own after the constructor: shown by its own visibility, whatever the constructor's,
/// and kept or left out by `Api::retain` on its own, while the constructor's signature still lists its parameter.
fn promoted_properties(declared: &Declared, callable: &Callable) -> Vec<Property> {
    if !declared.name.eq_ignore_ascii_case(CONSTRUCTOR) {
        return Vec::new();
    }
    callable
        .parameters
        .iter()
        .filter_map(|parameter| {
            Some(Property {
                declared: Declared {
                    name: parameter.name.clone(),
                    line: parameter.line,
                    doc: parameter.doc.clone(),
                    attributes: parameter.attributes.clone(),
                },
                modifiers: parameter.promotion?,
                written_type: parameter.written_type.clone(),
                default: None,
                hooks: None,
                promoted: true,
            })
        })
        .collect()
}
