//! A tiny evaluator for the literal ARM template expressions Bicep emits in
//! names and `dependsOn`: string literals, `format`, `concat`, `parameters`
//! (their literal defaults), `variables` and `resourceId`.

mod parser;

use crate::constants::MAX_EXPRESSION_DEPTH;
use crate::payload::template_expression;
use parser::Parser;
use serde_json::Value;

/// The expressions of one compiled template, which `parameters` and `variables` read.
pub struct Expressions<'a> {
    pub template: &'a Value,
}

/// What a literal expression evaluates to.
#[derive(Debug, PartialEq, Eq)]
pub enum Evaluated {
    /// A string: a name, or a part of one.
    Text(String),
    /// A `resourceId(…)`: the resource's type and its names, joined with `/`.
    Resource(String, String),
}

impl Expressions<'_> {
    /// What `value` evaluates to: itself when it isn't an expression (`[[` escapes a literal `[`), `None` when it uses
    /// anything but literals, `format`, `concat`, `parameters` with literal defaults, `variables` and `resourceId`.
    pub fn evaluate(&self, value: &str) -> Option<Evaluated> {
        self.evaluate_at(value, 0)
    }

    fn evaluate_at(&self, value: &str, depth: usize) -> Option<Evaluated> {
        if !template_expression(value) {
            return Some(Evaluated::Text(value.replacen("[[", "[", 1)));
        }
        let mut parser = Parser {
            chars: value[1..value.len() - 1].chars().collect(),
            at: 0,
        };
        let result = self.call(&mut parser, depth)?;
        parser.skip();
        (parser.at == parser.chars.len()).then_some(result)
    }

    fn call(&self, p: &mut Parser, depth: usize) -> Option<Evaluated> {
        if depth > MAX_EXPRESSION_DEPTH {
            return None;
        }
        p.skip();
        if p.peek() == Some('\'') {
            return p.string().map(Evaluated::Text);
        }
        let name = p.identifier()?;
        p.expect('(')?;
        let arguments = self.arguments(p, depth)?;
        let texts: Option<Vec<String>> = arguments
            .iter()
            .map(|a| match a {
                Evaluated::Text(t) => Some(t.clone()),
                Evaluated::Resource(..) => None,
            })
            .collect();
        self.apply(&name, &texts?, depth)
    }

    /// The comma-separated arguments after a function's `(`, through its `)`.
    fn arguments(&self, p: &mut Parser, depth: usize) -> Option<Vec<Evaluated>> {
        let mut arguments = vec![];
        loop {
            p.skip();
            if p.peek() == Some(')') {
                p.at += 1;
                break;
            }
            arguments.push(self.call(p, depth + 1)?);
            p.skip();
            match p.next()? {
                ',' => continue,
                ')' => break,
                _ => return None,
            }
        }
        Some(arguments)
    }

    fn apply(&self, name: &str, texts: &[String], depth: usize) -> Option<Evaluated> {
        match name.to_lowercase().as_str() {
            "concat" => Some(Evaluated::Text(texts.concat())),
            "format" => {
                let (pattern, values) = texts.split_first()?;
                let mut out = pattern.clone();
                for (i, v) in values.iter().enumerate() {
                    out = out.replace(&format!("{{{i}}}"), v);
                }
                Some(Evaluated::Text(out))
            }
            "parameters" => {
                let default = &self.template["parameters"][texts.first()?]["defaultValue"];
                let text = default.as_str()?;
                self.evaluate_at(text, depth + 1)
            }
            "variables" => {
                let text = self.template["variables"][texts.first()?].as_str()?;
                self.evaluate_at(text, depth + 1)
            }
            "resourceid" => {
                // resourceId([subscriptionId], [resourceGroupName], type, name…): the type has a slash.
                let at = texts.iter().position(|t| t.contains('/'))?;
                let names = &texts[at + 1..];
                (!names.is_empty()).then(|| Evaluated::Resource(texts[at].clone(), names.join("/")))
            }
            _ => None,
        }
    }
}
