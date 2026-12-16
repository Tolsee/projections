//! Expressions by precedence: binary, ternary and assignment operators, and prefix operators and casts.

use super::*;

impl Parser<'_> {
    pub(super) fn expr(&mut self, minimum: u8) -> Parsed<Expr> {
        let start = self.start();
        let mut left = self.unary()?;
        while let Some(token) = self.peek().cloned() {
            if token.is("?") && minimum <= TERNARY {
                self.at += 1;
                let then = if self.eat(":") {
                    None
                } else {
                    let then = self.expr(ASSIGNMENT)?;
                    self.expect(":")?;
                    Some(Box::new(then))
                };
                let otherwise = self.expr(TERNARY + 1)?;
                left = self.expr_from(
                    ExprKind::Ternary {
                        condition: Box::new(left),
                        then,
                        otherwise: Box::new(otherwise),
                    },
                    start,
                );
                continue;
            }
            if token.kind == Kind::Punct && ASSIGNMENTS.contains(&token.text.as_str()) && minimum <= ASSIGNMENT {
                self.at += 1;
                self.eat("&");
                let value = self.expr(ASSIGNMENT)?;
                left = self.expr_from(
                    ExprKind::Assign {
                        op: token.text,
                        target: Box::new(left),
                        value: Box::new(value),
                    },
                    start,
                );
                continue;
            }
            let Some((precedence, right)) = binary(&token) else { break };
            if precedence < minimum {
                break;
            }
            self.at += 1;
            let operand = self.expr(if right { precedence } else { precedence + 1 })?;
            left = self.expr_from(
                ExprKind::Binary {
                    op: token.text.to_ascii_lowercase(),
                    left: Box::new(left),
                    right: Box::new(operand),
                },
                start,
            );
        }
        Ok(left)
    }

    pub(super) fn unary(&mut self) -> Parsed<Expr> {
        if self.depth >= MAX_NESTING {
            return Err(TOO_DEEP.to_owned());
        }
        self.depth += 1;
        let unary = self.unary_inner();
        self.depth -= 1;
        unary
    }

    fn unary_inner(&mut self) -> Parsed<Expr> {
        let start = self.start();
        let token = self.peek().cloned().ok_or("unexpected end of file")?;
        let op = if token.kind == Kind::Punct && ["!", "-", "+", "~", "@", "&", "++", "--"].contains(&token.text.as_str()) {
            Some((token.text.clone(), UNARY))
        } else if token.is("(")
            && self.peek_at(1).is_some_and(|t| CASTS.iter().any(|c| t.is_word(c)))
            && self.peek_at(2).is_some_and(|t| t.is(")"))
        {
            let cast = format!("({})", self.peek_at(1).unwrap().text.to_ascii_lowercase());
            self.at += 2;
            Some((cast, UNARY))
        } else if [
            "include",
            "include_once",
            "require",
            "require_once",
            "print",
            "yield",
            "throw",
            "clone",
        ]
        .iter()
        .any(|word| token.is_word(word))
        {
            let precedence = if token.is_word("clone") { UNARY } else { LANGUAGE_CONSTRUCT };
            Some((token.text.to_ascii_lowercase(), precedence))
        } else {
            None
        };
        if let Some((op, precedence)) = op {
            self.at += 1;
            if op == "yield" && (self.at_end_of_statement() || self.is(")") || self.is(",")) {
                return Ok(self.expr_from(ExprKind::Other, start));
            }
            if op == "yield" {
                self.eat_word("from");
            }
            let operand = self.expr(precedence)?;
            if op == "yield" && self.eat("=>") {
                // `yield $key => $value`.
                let value = self.expr(precedence)?;
                return Ok(self.expr_from(
                    ExprKind::Unary {
                        op,
                        operand: Box::new(value),
                    },
                    start,
                ));
            }
            return Ok(self.expr_from(
                ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                start,
            ));
        }
        let primary = self.primary()?;
        self.postfix(primary, start)
    }
}
