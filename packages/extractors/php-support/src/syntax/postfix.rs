//! What follows an expression: calls, property and static access, indexing; and argument and array item lists.

use super::*;

impl Parser<'_> {
    pub(super) fn postfix(&mut self, mut expr: Expr, start: (usize, usize)) -> Parsed<Expr> {
        loop {
            if self.is("->") || self.is("?->") {
                let nullsafe = self.next()?.text == "?->";
                let member = self.next()?;
                let name = match member.kind {
                    Kind::Name => member.text,
                    Kind::Variable => member.text,
                    _ if member.is("{") => {
                        self.skip_balanced("{")?;
                        "{…}".into()
                    }
                    _ => return Err(format!("unexpected `{}` after -> on line {}", member.text, member.line)),
                };
                if self.is("(") {
                    let args = self.args()?;
                    expr = self.expr_from(
                        ExprKind::Call {
                            callee: Callee::Method {
                                receiver: Box::new(expr),
                                name,
                                nullsafe,
                            },
                            args,
                        },
                        start,
                    );
                } else {
                    expr = self.expr_from(
                        ExprKind::Property {
                            receiver: Box::new(expr),
                            name,
                            nullsafe,
                        },
                        start,
                    );
                }
            } else if self.eat("::") {
                let member = self.next()?;
                match member.kind {
                    Kind::Variable => {
                        expr = self.expr_from(
                            ExprKind::StaticProperty {
                                class: Box::new(expr),
                                name: member.text[1..].to_owned(),
                            },
                            start,
                        );
                    }
                    Kind::Name if self.is("(") => {
                        let args = self.args()?;
                        expr = self.expr_from(
                            ExprKind::Call {
                                callee: Callee::Static {
                                    class: Box::new(expr),
                                    name: member.text,
                                },
                                args,
                            },
                            start,
                        );
                    }
                    Kind::Name => {
                        expr = self.expr_from(
                            ExprKind::ClassConstant {
                                class: Box::new(expr),
                                name: member.text,
                            },
                            start,
                        );
                    }
                    _ if member.is("{") => {
                        self.skip_balanced("{")?;
                        expr = self.expr_from(ExprKind::Other, start);
                    }
                    _ => return Err(format!("unexpected `{}` after :: on line {}", member.text, member.line)),
                }
            } else if self.is("(") {
                let args = self.args()?;
                let callee = match expr.kind {
                    ExprKind::Name(name) => Callee::Function(name),
                    _ => Callee::Dynamic(Box::new(expr)),
                };
                expr = self.expr_from(ExprKind::Call { callee, args }, start);
            } else if self.eat("[") {
                let index = if self.is("]") { None } else { Some(Box::new(self.expr(0)?)) };
                self.expect("]")?;
                expr = self.expr_from(
                    ExprKind::Index {
                        target: Box::new(expr),
                        index,
                    },
                    start,
                );
            } else if self.is("{") && matches!(expr.kind, ExprKind::Variable(_)) && !self.peek().is_some_and(|t| t.spaced) {
                // `$string{0}`, removed in PHP 8 but still in old sources.
                self.at += 1;
                self.skip_balanced("{")?;
                expr = self.expr_from(ExprKind::Other, start);
            } else if self.is("++") || self.is("--") {
                self.at += 1;
                expr = self.expr_from(ExprKind::Other, start);
            } else {
                return Ok(expr);
            }
        }
    }

    pub(super) fn args(&mut self) -> Parsed<Vec<Arg>> {
        self.expect("(")?;
        let mut args = Vec::new();
        while !self.eat(")") {
            let start = self.start();
            if self.is("...") && self.peek_at(1).is_some_and(|t| t.is(")")) {
                // A first-class callable: `strlen(...)`.
                self.at += 1;
                args.push(Arg {
                    name: None,
                    value: self.expr_from(ExprKind::Other, start),
                    spread: false,
                });
                continue;
            }
            let spread = self.eat("...");
            let named = self.peek().is_some_and(|t| t.kind == Kind::Name) && self.peek_at(1).is_some_and(|t| t.is(":"));
            let name = if named {
                let name = self.next()?.text;
                self.at += 1;
                Some(name)
            } else {
                None
            };
            let value = self.expr(0)?;
            args.push(Arg { name, value, spread });
            if !self.eat(",") {
                self.expect(")")?;
                break;
            }
        }
        Ok(args)
    }

    pub(super) fn items(&mut self, close: &str) -> Parsed<Vec<Item>> {
        let mut items = Vec::new();
        while !self.eat(close) {
            if self.eat(",") {
                // A skipped element of a destructuring: `[, $second]`.
                continue;
            }
            let spread = self.eat("...");
            let first = self.expr(0)?;
            let item = if self.eat("=>") {
                Item {
                    key: Some(first),
                    value: self.expr(0)?,
                    spread,
                }
            } else {
                Item {
                    key: None,
                    value: first,
                    spread,
                }
            };
            items.push(item);
            if !self.eat(",") {
                self.expect(close)?;
                break;
            }
        }
        Ok(items)
    }
}
