//! Statements at a file's top level and in its blocks: namespaces, the declarations they hold, and the control
//! structures and expressions around them, skipped.

use super::*;
use crate::lex::{Kind, Token};
use crate::print::expression;
use anyhow::{Result, anyhow};

/// Control structures whose parenthesized condition comes before their block.
const CONDITIONED: [&str; 8] = ["if", "elseif", "while", "for", "foreach", "switch", "catch", "declare"];

/// Control structures whose block follows their keyword.
const UNCONDITIONED: [&str; 4] = ["else", "try", "finally", "do"];

/// The keywords that end an alternative-syntax block (`endif;`).
const ENDINGS: [&str; 6] = ["endif", "endwhile", "endfor", "endforeach", "endswitch", "enddeclare"];

impl<'a> Parser<'a> {
    pub(super) fn statements(&mut self, block: bool) -> Result<()> {
        loop {
            match self.peek(0) {
                None if block => return Err(self.error("a block is never closed")),
                None => return Ok(()),
                Some(token) if token.is("}") => {
                    if !block {
                        return Err(self.error("unexpected `}`"));
                    }
                    self.i += 1;
                    return Ok(());
                }
                Some(_) => self.statement()?,
            }
        }
    }

    pub(super) fn statement(&mut self) -> Result<()> {
        let start = self.i;
        let attributes = self.attributes()?;
        let mut modifiers = Modifiers::default();
        while self.class_modifier(&mut modifiers) {}
        let Some(token) = self.peek(0) else {
            return Err(self.error("attributes or modifiers declare nothing"));
        };
        let next = self.peek(1);
        let declares_class = ["class", "interface", "trait"].iter().any(|keyword| token.is(keyword))
            || (token.is("enum") && next.is_some_and(|next| next.kind == Kind::Name));
        if declares_class && next.is_some_and(|next| next.kind == Kind::Name) {
            return self.class_like(start, attributes, modifiers);
        }
        let named_function = next.is_some_and(|next| next.kind == Kind::Name)
            || (next.is_some_and(|next| next.is("&")) && self.peek(2).is_some_and(|after| after.kind == Kind::Name));
        if token.is("function") && named_function {
            return self.function(start, attributes);
        }
        if token.is("namespace") && next.is_some_and(|next| next.kind == Kind::Name || next.is("{")) {
            return self.namespace();
        }
        if token.is("const") {
            return self.namespace_constants(start, attributes);
        }
        self.control_or_expression()
    }

    pub(super) fn class_modifier(&mut self, modifiers: &mut Modifiers) -> bool {
        // `readonly` only modifies a class it comes before; `readonly function` is a call to a function so named.
        let applies = |offset: usize| {
            self.peek(offset)
                .is_some_and(|token| ["class", "abstract", "final", "readonly"].iter().any(|keyword| token.is(keyword)))
        };
        if self.at("abstract") && applies(1) {
            modifiers.abstract_ = true;
        } else if self.at("final") && applies(1) {
            modifiers.final_ = true;
        } else if self.at("readonly") && applies(1) {
            modifiers.readonly = true;
        } else {
            return false;
        }
        self.i += 1;
        true
    }

    pub(super) fn namespace(&mut self) -> Result<()> {
        self.i += 1;
        let name = if self.peek(0).is_some_and(|token| token.kind == Kind::Name) {
            self.name()?.text.trim_start_matches('\\').to_owned()
        } else {
            String::new()
        };
        if self.eat(";") {
            self.namespace = name;
            return Ok(());
        }
        self.expect("{")?;
        self.namespace = name;
        self.statements(true)?;
        self.namespace = String::new();
        Ok(())
    }

    pub(super) fn control_or_expression(&mut self) -> Result<()> {
        if CONDITIONED.iter().any(|keyword| self.at(keyword)) {
            self.i += 1;
            if self.at("(") {
                self.group()?;
            }
            return self.body();
        }
        if UNCONDITIONED.iter().any(|keyword| self.at(keyword)) {
            self.i += 1;
            return self.body();
        }
        if self.eat("{") {
            return self.statements(true);
        }
        if ENDINGS.iter().any(|keyword| self.at(keyword)) {
            self.i += 1;
            self.eat(";");
            return Ok(());
        }
        let label = self.at("case") || (self.at("default") && self.peek(1).is_some_and(|next| next.is(":") || next.is(";")));
        if label {
            self.i += 1;
            return self.label();
        }
        // Anything else is an expression or a statement this extractor doesn't read (`use`, `return`, `echo`).
        self.until(&[";", "}"])?;
        self.eat(";");
        Ok(())
    }

    /// The rest of a `switch`'s `case` or `default` label, past its `:` (or `;`): the statements after it are read
    /// on their own. A ternary's `:` in the case's value doesn't end it.
    pub(super) fn label(&mut self) -> Result<()> {
        let mut ternaries = 0usize;
        loop {
            self.until(&[":", ";", "?"])?;
            let ends = self.at(";") || (self.at(":") && ternaries == 0);
            if self.at("?") {
                ternaries += 1;
            } else if !ends {
                ternaries -= 1;
            }
            self.i += 1;
            if ends {
                return Ok(());
            }
        }
    }

    /// A control structure's body: a block read as statements, the `:` of the alternative syntax, or nothing (a
    /// single statement follows and is read on its own).
    pub(super) fn body(&mut self) -> Result<()> {
        if self.eat("{") {
            return self.statements(true);
        }
        self.eat(":");
        self.eat(";");
        Ok(())
    }

    pub(super) fn declared(&self, start: usize, name: &Token, attributes: Vec<String>) -> Declared {
        Declared {
            name: name.text.clone(),
            line: name.line,
            doc: self.doc(start),
            attributes,
        }
    }

    pub(super) fn push(&mut self, item: Item) {
        self.found.push(Declaration {
            namespace: self.namespace.clone(),
            item,
        });
    }

    pub(super) fn function(&mut self, start: usize, attributes: Vec<String>) -> Result<()> {
        self.i += 1;
        let by_reference = self.eat("&");
        let name = self.name()?;
        let declared = self.declared(start, name, attributes);
        let callable = self.callable(by_reference)?;
        if self.at("{") {
            self.group()?;
        } else {
            self.expect(";")?;
        }
        self.push(Item::Function(Function { declared, callable }));
        Ok(())
    }

    pub(super) fn namespace_constants(&mut self, start: usize, attributes: Vec<String>) -> Result<()> {
        self.i += 1;
        let line = self.line();
        for part in split(self.until(&[";"])?) {
            let at = part
                .iter()
                .position(|token| token.is("="))
                .ok_or_else(|| anyhow!("line {line}: a constant has no value"))?;
            let name = part
                .first()
                .filter(|_| at == 1)
                .ok_or_else(|| anyhow!("line {line}: a constant has no name"))?;
            let declared = self.declared(start, name, attributes.clone());
            self.push(Item::Constant(NamespaceConstant {
                declared,
                value: expression(&part[at + 1..]),
            }));
        }
        self.expect(";")
    }
}
