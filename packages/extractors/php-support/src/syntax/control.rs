//! Control flow: `if` with its `elseif`s and `else`, loops' headers and bodies, and `switch`.

use super::*;

impl Parser<'_> {
    pub(super) fn if_statement(&mut self) -> Parsed<StmtKind> {
        self.at += 1;
        let mut branches = Vec::new();
        let condition = self.parenthesized()?;
        let body = self.control_body(&["elseif", "else", "endif"])?;
        branches.push((condition, body));
        let mut otherwise = None;
        loop {
            if self.eat_word("elseif")
                || (self.is_word("else") && self.peek_at(1).is_some_and(|t| t.is_word("if")) && {
                    self.at += 2;
                    true
                })
            {
                let condition = self.parenthesized()?;
                let body = self.control_body(&["elseif", "else", "endif"])?;
                branches.push((condition, body));
            } else if self.eat_word("else") {
                otherwise = Some(self.control_body(&["endif"])?);
                break;
            } else {
                break;
            }
        }
        if self.eat_word("endif") {
            self.end_of_statement()?;
        }
        Ok(StmtKind::If { branches, otherwise })
    }

    pub(super) fn loop_statement(&mut self, keyword: &str) -> Parsed<StmtKind> {
        self.at += 1;
        self.expect("(")?;
        let mut header = Vec::new();
        while !self.is(")") {
            if self.eat(";") || self.eat(",") || self.eat_word("as") || self.eat("=>") {
                continue;
            }
            if self.eat("&") {
                continue;
            }
            header.push(self.expr(0)?);
        }
        self.expect(")")?;
        let end = format!("end{keyword}");
        let body = if keyword == "switch" {
            self.switch_body()?
        } else if keyword == "while" && self.eat(";") {
            Vec::new()
        } else {
            self.control_body(&[end.as_str()])?
        };
        if self.eat_word(&end) {
            self.end_of_statement()?;
        }
        Ok(StmtKind::Loop {
            keyword: keyword.to_owned(),
            header,
            body,
        })
    }

    pub(super) fn switch_body(&mut self) -> Parsed<Vec<Stmt>> {
        let alternative = self.eat(":");
        if !alternative {
            self.expect("{")?;
        }
        let close = if alternative { "endswitch" } else { "}" };
        let mut body = Vec::new();
        loop {
            if self.peek().is_none() {
                return Err("unterminated switch".into());
            }
            if self.is(close) || self.is_word(close) {
                if !alternative {
                    self.at += 1;
                }
                return Ok(body);
            }
            if self.eat_word("case") {
                self.expr(0)?;
                if !(self.eat(":") || self.eat(";")) {
                    return Err("expected `:` after a case".into());
                }
            } else if self.eat_word("default") {
                if !(self.eat(":") || self.eat(";")) {
                    return Err("expected `:` after default".into());
                }
            } else {
                body.push(self.statement());
            }
        }
    }
}
