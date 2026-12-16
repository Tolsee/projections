//! Statements: reading them until a close, recovering from one it can't read, and which statement a keyword starts.

use super::*;

impl Parser<'_> {
    pub(super) fn statements_until(&mut self, close: Option<&str>) -> Vec<Stmt> {
        let mut statements = Vec::new();
        loop {
            while self.peek().is_some_and(|t| t.kind == Kind::DocComment) || self.eat(";") || self.eat("?>") {
                if self.peek().is_some_and(|t| t.kind == Kind::DocComment) {
                    self.at += 1;
                }
            }
            match (self.peek(), close) {
                (None, _) => break,
                (Some(token), Some(close)) if token.is(close) => break,
                _ => {}
            }
            statements.push(self.statement());
        }
        statements
    }

    /// One statement; one the reader can't read is [`StmtKind::Unparsed`], ending at the statement's end.
    pub(super) fn statement(&mut self) -> Stmt {
        let (start, line) = self.start();
        let at = self.at;
        self.depth += 1;
        let read = match self.depth > MAX_NESTING {
            true => Err(TOO_DEEP.to_owned()),
            false => self.statement_kind(),
        };
        self.depth -= 1;
        let kind = match read {
            Ok(kind) => kind,
            Err(reason) => {
                self.at = at;
                self.recover();
                StmtKind::Unparsed(reason)
            }
        };
        if self.at == at {
            // Never stall on a token nothing reads.
            self.at += 1;
        }
        Stmt {
            kind,
            line,
            span: start..self.end().max(start),
        }
    }

    /// Skips to just past the end of the statement starting here: a `;` outside brackets, or the `}` closing a block
    /// that isn't followed by more of an expression.
    pub(super) fn recover(&mut self) {
        let mut depth = 0usize;
        while let Some(token) = self.peek().cloned() {
            if depth == 0 && token.is("}") {
                return;
            }
            self.at += 1;
            if token.is("(") || token.is("[") || token.is("{") || token.kind == Kind::AttributeOpen {
                depth += 1;
            } else if token.is(")") || token.is("]") || token.is("}") {
                depth = depth.saturating_sub(1);
                let continues = self
                    .peek()
                    .is_some_and(|t| t.is(")") || t.is(",") || t.is("->") || t.is("?->") || t.is(";") || t.is("("));
                if depth == 0 && token.is("}") && !continues {
                    return;
                }
            } else if depth == 0 && (token.is(";") || token.is("?>")) {
                return;
            }
        }
    }

    pub(super) fn body(&mut self) -> Parsed<Vec<Stmt>> {
        if self.eat("{") {
            let body = self.statements_until(Some("}"));
            self.expect("}")?;
            return Ok(body);
        }
        let statement = self.statement();
        Ok(match statement.kind {
            StmtKind::Block(body) => body,
            _ => vec![statement],
        })
    }

    /// A control structure's body, in braces, as one statement, or in the alternative syntax (`: … endif;`).
    pub(super) fn control_body(&mut self, ends: &[&str]) -> Parsed<Vec<Stmt>> {
        if !self.eat(":") {
            return self.body();
        }
        let mut body = Vec::new();
        loop {
            if self.peek().is_none() {
                return Err("unterminated alternative syntax".into());
            }
            if ends.iter().any(|end| self.is_word(end)) {
                return Ok(body);
            }
            body.push(self.statement());
        }
    }

    pub(super) fn parenthesized(&mut self) -> Parsed<Expr> {
        self.expect("(")?;
        let expr = self.expr(0)?;
        self.expect(")")?;
        Ok(expr)
    }
}
