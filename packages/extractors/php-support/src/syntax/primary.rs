//! Primary expressions: literals, arrays, variables, names, closures, `new` and class references.

use super::*;

impl Parser<'_> {
    pub(super) fn primary(&mut self) -> Parsed<Expr> {
        let start = self.start();
        self.skip_attributes()?;
        let token = self.next()?;
        let kind = match &token.kind {
            Kind::String { interpolated } => ExprKind::String {
                value: token.value.clone(),
                interpolated: *interpolated,
            },
            Kind::Number => ExprKind::Number(token.text.clone()),
            Kind::Variable => ExprKind::Variable(token.text[1..].to_owned()),
            Kind::Name => return self.named(token, start),
            Kind::Punct if token.is("[") => ExprKind::Array(self.items("]")?),
            Kind::Punct if token.is("(") => {
                let inner = self.expr(0)?;
                self.expect(")")?;
                // A parenthesized expression keeps its parentheses in its span.
                return Ok(Expr {
                    span: start.0..self.end(),
                    ..inner
                });
            }
            Kind::Punct if token.is("$") => {
                // A variable variable: `$$name` or `${expr}`.
                if self.eat("{") {
                    self.skip_balanced("{")?;
                } else {
                    self.next()?;
                }
                ExprKind::Other
            }
            _ => return Err(format!("unexpected `{}` on line {}", token.text, token.line)),
        };
        Ok(self.expr_from(kind, start))
    }

    /// An expression starting with a name: a keyword expression (`new`, `function`, `fn`, `match`, `array(`,
    /// `list(`, `isset(`), or a constant or function name.
    pub(super) fn named(&mut self, token: Token, start: (usize, usize)) -> Parsed<Expr> {
        let word = token.text.to_ascii_lowercase();
        match word.as_str() {
            "new" => return self.new_expression(start),
            "static" if self.is_word("function") || self.is_word("fn") => {
                let token = self.next()?;
                return self.named(token, start);
            }
            "function" | "fn" => {
                self.eat("&");
                let function = if word == "fn" {
                    let params = self.params()?;
                    if self.eat(":") {
                        self.skip_type()?;
                    }
                    self.expect("=>")?;
                    let body_start = self.start();
                    let value = self.expr(ASSIGNMENT)?;
                    let span = body_start.0..self.end();
                    Function {
                        name: None,
                        params,
                        uses: Vec::new(),
                        body: vec![Stmt {
                            line: value.line,
                            kind: StmtKind::Return(Some(value)),
                            span,
                        }],
                        arrow: true,
                        line: token.line,
                    }
                } else {
                    self.function_rest(None, token.line)?
                };
                return Ok(self.expr_from(ExprKind::Closure(Box::new(function)), start));
            }
            "match" if self.is("(") => {
                self.at += 1;
                self.skip_balanced("(")?;
                self.expect("{")?;
                self.skip_balanced("{")?;
                return Ok(self.expr_from(ExprKind::Other, start));
            }
            "array" if self.is("(") => {
                self.at += 1;
                let items = self.items(")")?;
                return Ok(self.expr_from(ExprKind::Array(items), start));
            }
            "list" if self.is("(") => {
                self.at += 1;
                self.skip_balanced("(")?;
                return Ok(self.expr_from(ExprKind::Other, start));
            }
            _ => {}
        }
        Ok(self.expr_from(ExprKind::Name(token.text), start))
    }

    pub(super) fn new_expression(&mut self, start: (usize, usize)) -> Parsed<Expr> {
        self.skip_attributes()?;
        if self.is_word("class") {
            let line = self.next()?.line;
            let args = if self.is("(") { self.args()? } else { Vec::new() };
            let body = self.class_rest(None, "class".into(), line)?;
            return Ok(self.expr_from(
                ExprKind::New {
                    class: None,
                    args,
                    body: Some(Box::new(body)),
                },
                start,
            ));
        }
        let class_start = self.start();
        let class = match self.next()? {
            token if token.kind == Kind::Name => self.expr_from(ExprKind::Name(token.text), class_start),
            token if token.kind == Kind::Variable => {
                let variable = self.expr_from(ExprKind::Variable(token.text[1..].to_owned()), class_start);
                // `new $this->class` and `new static::$map['x']` instantiate what the property holds.
                self.class_reference(variable, class_start)?
            }
            token if token.is("(") => {
                let inner = self.expr(0)?;
                self.expect(")")?;
                inner
            }
            token => return Err(format!("unexpected `{}` after new on line {}", token.text, token.line)),
        };
        let args = if self.is("(") { self.args()? } else { Vec::new() };
        Ok(self.expr_from(
            ExprKind::New {
                class: Some(Box::new(class)),
                args,
                body: None,
            },
            start,
        ))
    }

    /// The property and index accesses after a `new $variable`, without calls.
    pub(super) fn class_reference(&mut self, mut expr: Expr, start: (usize, usize)) -> Parsed<Expr> {
        loop {
            if self.is("->") || self.is("?->") {
                let nullsafe = self.next()?.text == "?->";
                let name = self.name()?;
                expr = self.expr_from(
                    ExprKind::Property {
                        receiver: Box::new(expr),
                        name,
                        nullsafe,
                    },
                    start,
                );
            } else if self.eat("[") {
                let index = self.expr(0)?;
                self.expect("]")?;
                expr = self.expr_from(
                    ExprKind::Index {
                        target: Box::new(expr),
                        index: Some(Box::new(index)),
                    },
                    start,
                );
            } else {
                return Ok(expr);
            }
        }
    }
}
