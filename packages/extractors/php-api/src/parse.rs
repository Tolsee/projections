//! Reads the declarations of one PHP file from its tokens: namespaces, classes, interfaces, traits and enums with
//! their members, functions and namespace constants. Bodies are skipped, balanced, without being read; a declaration
//! inside a control block (`if (! function_exists('collect')) { function collect() … }`) is read as the file's own.

mod members;
mod model;
mod signatures;
mod statements;

pub use model::*;

use crate::lex::{Kind, Token};
use crate::print::expression;
use anyhow::{Result, anyhow};

struct Parser<'a> {
    tokens: &'a [Token],
    i: usize,
    namespace: String,
    found: Vec<Declaration>,
}

/// Symbols that open a bracketed group, and the symbols that close one.
const OPENERS: [&str; 4] = ["(", "[", "{", "#["];
const CLOSERS: [&str; 3] = [")", "]", "}"];

impl<'a> Parser<'a> {
    fn peek(&self, offset: usize) -> Option<&'a Token> {
        self.tokens.get(self.i + offset)
    }

    fn at(&self, text: &str) -> bool {
        self.peek(0).is_some_and(|token| token.is(text))
    }

    fn line(&self) -> usize {
        self.peek(0).or(self.tokens.last()).map_or(1, |token| token.line)
    }

    fn error(&self, message: &str) -> anyhow::Error {
        anyhow!("line {}: {message}", self.line())
    }

    fn eat(&mut self, text: &str) -> bool {
        let found = self.at(text);
        if found {
            self.i += 1;
        }
        found
    }

    fn expect(&mut self, text: &str) -> Result<()> {
        if self.eat(text) {
            return Ok(());
        }
        let found = self
            .peek(0)
            .map_or_else(|| "the end of the file".to_owned(), |token| format!("`{}`", token.text));
        Err(self.error(&format!("expected `{text}`, found {found}")))
    }

    fn name(&mut self) -> Result<&'a Token> {
        match self.peek(0) {
            Some(token) if token.kind == Kind::Name => {
                self.i += 1;
                Ok(token)
            }
            _ => Err(self.error("expected a name")),
        }
    }

    /// The tokens up to the first of `stops` outside brackets, which is left unread; brackets are read through
    /// balanced. Fails at the end of the file.
    fn until(&mut self, stops: &[&str]) -> Result<&'a [Token]> {
        let start = self.i;
        let mut depth = 0usize;
        loop {
            let Some(token) = self.peek(0) else {
                return Err(anyhow!(
                    "line {}: a declaration or statement is never ended",
                    self.tokens[start.min(self.tokens.len() - 1)].line
                ));
            };
            if depth == 0 && stops.iter().any(|stop| token.is(stop)) {
                return Ok(&self.tokens[start..self.i]);
            }
            if token.kind == Kind::Symbol && OPENERS.contains(&token.text.as_str()) {
                depth += 1;
            } else if token.kind == Kind::Symbol && CLOSERS.contains(&token.text.as_str()) {
                if depth == 0 {
                    return Err(self.error(&format!("unexpected `{}`", token.text)));
                }
                depth -= 1;
            }
            self.i += 1;
        }
    }

    /// A bracketed group from its opener past its closer; its inner tokens.
    fn group(&mut self) -> Result<&'a [Token]> {
        let opener = self.peek(0).ok_or_else(|| self.error("expected a bracket"))?;
        let closer = match opener.text.as_str() {
            "(" => ")",
            "[" | "#[" => "]",
            "{" => "}",
            _ => return Err(self.error("expected a bracket")),
        };
        self.i += 1;
        let inner = self.until(&[closer])?;
        self.i += 1;
        Ok(inner)
    }

    /// The doc comment on the tokens from `start` to the current one: the last, nearest the declaration.
    fn doc(&self, start: usize) -> Doc {
        let end = (self.i + 1).min(self.tokens.len());
        Doc::read(self.tokens[start..end].iter().rev().find_map(|token| token.doc.as_deref()))
    }

    /// The attribute groups at the current token (`#[A, B(1)]`), each attribute written alone (`#[A]`, `#[B(1)]`).
    fn attributes(&mut self) -> Result<Vec<String>> {
        let mut found = Vec::new();
        while self.at("#[") {
            let inner = self.group()?;
            found.extend(
                split(inner)
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .map(|part| format!("#[{}]", expression(part))),
            );
        }
        Ok(found)
    }
}

/// `tokens` split at its commas outside brackets.
fn split(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (index, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Symbol {
            continue;
        }
        if OPENERS.contains(&token.text.as_str()) {
            depth += 1;
        } else if CLOSERS.contains(&token.text.as_str()) {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && token.text == "," {
            parts.push(&tokens[start..index]);
            start = index + 1;
        }
    }
    parts.push(&tokens[start..]);
    parts
}

/// The names of a list (`extends A, \B\C`), as written.
fn names(tokens: &[Token]) -> Vec<String> {
    tokens
        .iter()
        .filter(|token| token.kind == Kind::Name)
        .map(|token| token.text.clone())
        .collect()
}

/// The declarations of a file's `tokens`, in order; an error, naming the line, for a file this parser can't read.
pub fn declarations(tokens: &[Token]) -> Result<Vec<Declaration>> {
    let mut parser = Parser {
        tokens,
        i: 0,
        namespace: String::new(),
        found: Vec::new(),
    };
    parser.statements(false)?;
    Ok(parser.found)
}

#[cfg(test)]
mod tests;
