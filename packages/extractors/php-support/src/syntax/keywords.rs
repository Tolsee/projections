//! Which statement a token starts: a keyword's statement, or an expression statement.

use super::*;

impl Parser<'_> {
    pub(super) fn statement_kind(&mut self) -> Parsed<StmtKind> {
        self.skip_attributes()?;
        let token = self.peek().cloned().ok_or("unexpected end of file")?;
        if token.is("{") {
            self.at += 1;
            let body = self.statements_until(Some("}"));
            self.expect("}")?;
            return Ok(StmtKind::Block(body));
        }
        if token.kind != Kind::Name {
            return self.expression_statement();
        }
        let word = token.text.to_ascii_lowercase();
        let next = self.peek_at(1).cloned();
        let followed = |punct: &str| next.as_ref().is_some_and(|t| t.is(punct));
        // A keyword used as a name (`Route::if`) is a static call's class or method, never a statement keyword.
        if followed("::") || followed("->") {
            return self.expression_statement();
        }
        if followed(":") && !["else", "default", "case"].contains(&word.as_str()) {
            // A `goto` label.
            self.at += 2;
            return Ok(StmtKind::Other);
        }
        match word.as_str() {
            "if" => self.if_statement(),
            "foreach" | "for" | "while" | "switch" => self.loop_statement(&word),
            "do" => {
                self.at += 1;
                let body = self.body()?;
                if !self.eat_word("while") {
                    return Err("expected `while` after a `do` block".into());
                }
                let header = vec![self.parenthesized()?];
                self.end_of_statement()?;
                Ok(StmtKind::Loop {
                    keyword: word,
                    header,
                    body,
                })
            }
            "try" => {
                self.at += 1;
                let body = self.body()?;
                let mut catches = Vec::new();
                while self.eat_word("catch") {
                    self.expect("(")?;
                    self.skip_balanced("(")?;
                    catches.push(self.body()?);
                }
                let finally = if self.eat_word("finally") { Some(self.body()?) } else { None };
                Ok(StmtKind::Try { body, catches, finally })
            }
            "return" => {
                self.at += 1;
                let value = if self.at_end_of_statement() || self.is("}") {
                    None
                } else {
                    Some(self.expr(0)?)
                };
                self.end_of_statement()?;
                Ok(StmtKind::Return(value))
            }
            "namespace" if !followed("\\") => {
                self.at += 1;
                let name = if self.peek().is_some_and(|t| t.kind == Kind::Name) {
                    self.name()?
                } else {
                    String::new()
                };
                if self.eat("{") {
                    let body = self.statements_until(Some("}"));
                    self.expect("}")?;
                    return Ok(StmtKind::Namespace { name, body: Some(body) });
                }
                self.end_of_statement()?;
                Ok(StmtKind::Namespace { name, body: None })
            }
            "use" => self.use_statement(),
            "abstract" | "final" | "readonly" | "class" | "interface" | "trait" | "enum"
                if word != "enum" || next.as_ref().is_some_and(|t| t.kind == Kind::Name) =>
            {
                while self.eat_word("abstract") || self.eat_word("final") || self.eat_word("readonly") {}
                Ok(StmtKind::Class(self.class_declaration()?))
            }
            "function" if next.as_ref().is_some_and(|t| t.kind == Kind::Name || t.is("&")) => {
                self.at += 1;
                self.eat("&");
                let name = self.name()?;
                let mut function = self.function_rest(Some(name), token.line)?;
                function.arrow = false;
                Ok(StmtKind::Function(function))
            }
            "declare" | "echo" | "print" | "global" | "unset" | "break" | "continue" | "goto" | "const" => self.other_statement(),
            "static" if next.as_ref().is_some_and(|t| t.kind == Kind::Variable) => self.other_statement(),
            _ => self.expression_statement(),
        }
    }

    pub(super) fn other_statement(&mut self) -> Parsed<StmtKind> {
        self.recover();
        Ok(StmtKind::Other)
    }

    pub(super) fn expression_statement(&mut self) -> Parsed<StmtKind> {
        let expr = self.expr(0)?;
        self.end_of_statement()?;
        Ok(StmtKind::Expr(expr))
    }
}
