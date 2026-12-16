//! The parser's view of its tokens: peeking, consuming, expecting, and skipping what it doesn't model (attributes, types).

use super::*;

impl Parser<'_> {
    pub(super) fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    pub(super) fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.at + offset)
    }

    pub(super) fn is(&self, punct: &str) -> bool {
        self.peek().is_some_and(|t| t.is(punct))
    }

    pub(super) fn is_word(&self, word: &str) -> bool {
        self.peek().is_some_and(|t| t.is_word(word))
    }

    /// Whether the next token ends a statement: `;`, `?>` or the end of the file.
    pub(super) fn at_end_of_statement(&self) -> bool {
        self.peek().is_none_or(|t| t.is(";") || t.is("?>"))
    }

    pub(super) fn next(&mut self) -> Parsed<Token> {
        let token = self.peek().cloned().ok_or_else(|| "unexpected end of file".to_owned())?;
        self.at += 1;
        Ok(token)
    }

    pub(super) fn eat(&mut self, punct: &str) -> bool {
        let found = self.is(punct);
        if found {
            self.at += 1;
        }
        found
    }

    pub(super) fn eat_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.at += 1;
        }
        found
    }

    pub(super) fn expect(&mut self, punct: &str) -> Parsed<()> {
        if self.eat(punct) {
            return Ok(());
        }
        Err(match self.peek() {
            Some(token) => format!("expected `{punct}`, found `{}` on line {}", token.text, token.line),
            None => format!("expected `{punct}` before the end of the file"),
        })
    }

    pub(super) fn end_of_statement(&mut self) -> Parsed<()> {
        if self.eat(";") || self.eat("?>") || self.peek().is_none() || self.is("}") {
            return Ok(());
        }
        self.expect(";")
    }

    pub(super) fn start(&self) -> (usize, usize) {
        self.peek()
            .map_or((self.source.len(), self.tokens.last().map_or(1, |t| t.line)), |t| {
                (t.span.start, t.line)
            })
    }

    /// Where the last token read ends.
    pub(super) fn end(&self) -> usize {
        self.at.checked_sub(1).map_or(0, |index| self.tokens[index].span.end)
    }

    pub(super) fn expr_from(&self, kind: ExprKind, (start, line): (usize, usize)) -> Expr {
        Expr {
            kind,
            line,
            span: start..self.end().max(start),
        }
    }

    pub(super) fn name(&mut self) -> Parsed<String> {
        match self.next()? {
            token if token.kind == Kind::Name => Ok(token.text),
            token => Err(format!("expected a name, found `{}` on line {}", token.text, token.line)),
        }
    }

    /// Skips tokens to just past the bracket matching the one just read.
    pub(super) fn skip_balanced(&mut self, open: &str) -> Parsed<()> {
        let close = match open {
            "(" => ")",
            "[" | "#[" => "]",
            _ => "}",
        };
        let mut depth = 1;
        while depth > 0 {
            let token = self.next()?;
            if token.is("(") || token.is("[") || token.is("{") || token.kind == Kind::AttributeOpen {
                depth += 1;
            } else if token.is(")") || token.is("]") || token.is("}") {
                depth -= 1;
                if depth == 0 && !token.is(close) {
                    return Err(format!("`{open}` closed by `{}` on line {}", token.text, token.line));
                }
            }
        }
        Ok(())
    }

    pub(super) fn skip_attributes(&mut self) -> Parsed<()> {
        while self
            .peek()
            .is_some_and(|t| t.kind == Kind::AttributeOpen || t.kind == Kind::DocComment)
        {
            let token = self.next()?;
            if token.kind == Kind::AttributeOpen {
                self.skip_balanced("#[")?;
            }
        }
        Ok(())
    }

    /// Skips a type, up to the token that follows it (a variable, `{`, `=>`, `;`, `=`, `,` or `)`).
    pub(super) fn skip_type(&mut self) -> Parsed<Option<String>> {
        let start = self.start().0;
        let mut any = false;
        while let Some(token) = self.peek() {
            let part = token.kind == Kind::Name || token.is("?") || token.is("|") || token.is("(") || token.is(")") && any;
            let intersection = token.is("&") && self.peek_at(1).is_some_and(|next| next.kind == Kind::Name || next.is("("));
            if !(part || intersection) {
                break;
            }
            // A `)` ends a parameter list rather than a DNF type unless one opened.
            if token.is(")") && !self.source[start..token.span.start].contains('(') {
                break;
            }
            any = true;
            self.at += 1;
        }
        Ok(any.then(|| self.source[start..self.end()].to_owned()))
    }
}
