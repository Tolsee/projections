//! Splits PHP source into tokens with their lines. Inline HTML outside `<?php … ?>` is skipped and `?>` ends a
//! statement as `;` does. Comments are dropped, except that the last doc comment (`/** … */`) before a token is kept
//! on it; string literals, heredocs and nowdocs are kept whole, so nothing inside them is read as code. Qualified
//! names (`\Acme\Ledger`, `namespace\Entry`) are one token.

use anyhow::{Result, bail};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// An identifier, keyword or qualified name.
    Name,
    /// A variable, without its `$`.
    Variable,
    /// A string literal, heredoc or nowdoc, as written.
    Text,
    Number,
    /// An operator or punctuation, the longest that matches.
    Symbol,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
    /// The doc comment just before the token, if any.
    pub doc: Option<String>,
}

impl Token {
    /// Whether the token is the keyword or symbol `text`; keywords are matched without regard to case, as PHP does.
    pub fn is(&self, text: &str) -> bool {
        match self.kind {
            Kind::Name => self.text.eq_ignore_ascii_case(text),
            Kind::Symbol => self.text == text,
            _ => false,
        }
    }
}

/// The operators made of several characters, longest first so the longest that matches wins.
const SYMBOLS: [&str; 41] = [
    "<=>", "===", "!==", "**=", "...", "<<=", ">>=", "??=", "?->", "#[", "::", "->", "=>", "==", "!=", "<>", "<=", ">=", "&&", "||", "??",
    "?:", "<<", ">>", "**", "++", "--", "+=", "-=", "*=", "/=", ".=", "%=", "&=", "|=", "^=", "(", ")", "[", "]", "?",
];

fn name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || !c.is_ascii()
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || !c.is_ascii()
}

struct Lexer {
    chars: Vec<char>,
    i: usize,
    line: usize,
    doc: Option<String>,
    tokens: Vec<Token>,
}

impl Lexer {
    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.i + offset).copied()
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars().enumerate().all(|(offset, c)| self.peek(offset) == Some(c))
    }

    fn starts_with_ignoring_case(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(offset, c)| self.peek(offset).is_some_and(|found| found.eq_ignore_ascii_case(&c)))
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.i += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn text(&self, from: usize) -> String {
        self.chars[from..self.i].iter().collect()
    }

    fn push(&mut self, kind: Kind, text: String, line: usize) {
        let doc = self.doc.take();
        self.tokens.push(Token { kind, text, line, doc });
    }

    /// Skips inline HTML to the next `<?php` or `<?=` (or a short `<?`), past it.
    fn html(&mut self) {
        while self.i < self.chars.len() {
            if self.starts_with_ignoring_case("<?php") {
                self.i += "<?php".len();
                return;
            }
            if self.starts_with("<?") {
                self.i += if self.starts_with("<?=") { "<?=".len() } else { "<?".len() };
                return;
            }
            self.advance();
        }
    }

    fn run(&mut self) -> Result<()> {
        self.html();
        while let Some(c) = self.peek(0) {
            let line = self.line;
            let start = self.i;
            if c.is_whitespace() {
                self.advance();
            } else if self.starts_with("?>") {
                self.i += "?>".len();
                self.push(Kind::Symbol, ";".to_owned(), line);
                self.html();
            } else if self.starts_with("/*") {
                self.block_comment(line)?;
            } else if self.starts_with("//") || (c == '#' && self.peek(1) != Some('[')) {
                while self.peek(0).is_some_and(|c| c != '\n') && !self.starts_with("?>") {
                    self.advance();
                }
            } else if c == '$' && self.peek(1).is_some_and(name_start) {
                self.advance();
                let from = self.i;
                while self.peek(0).is_some_and(name_char) {
                    self.advance();
                }
                let name = self.text(from);
                self.push(Kind::Variable, name, line);
            } else if name_start(c) || (c == '\\' && self.peek(1).is_some_and(name_start)) {
                self.name();
                let name = self.text(start);
                self.push(Kind::Name, name, line);
            } else if c.is_ascii_digit() || (c == '.' && self.peek(1).is_some_and(|c| c.is_ascii_digit())) {
                self.number();
                let number = self.text(start);
                self.push(Kind::Number, number, line);
            } else if c == '\'' || c == '"' || c == '`' {
                self.quoted(c, line)?;
                let text = self.text(start);
                self.push(Kind::Text, text, line);
            } else if self.starts_with("<<<") && self.heredoc(line)? {
                let text = self.text(start);
                self.push(Kind::Text, text.trim_end().to_owned(), line);
            } else {
                let symbol = SYMBOLS
                    .iter()
                    .find(|symbol| self.starts_with(symbol))
                    .map_or_else(|| c.to_string(), |symbol| (*symbol).to_owned());
                self.i += symbol.chars().count();
                self.push(Kind::Symbol, symbol, line);
            }
        }
        Ok(())
    }

    fn block_comment(&mut self, line: usize) -> Result<()> {
        let start = self.i;
        let doc = self.starts_with("/**") && self.peek(3) != Some('/');
        self.i += "/*".len();
        while !self.starts_with("*/") {
            if self.advance().is_none() {
                bail!("line {line}: a comment is never closed");
            }
        }
        self.i += "*/".len();
        if doc {
            self.doc = Some(self.text(start));
        }
        Ok(())
    }

    /// A name, with the namespace separators and further names of a qualified name.
    fn name(&mut self) {
        loop {
            if self.peek(0) == Some('\\') {
                self.advance();
            }
            while self.peek(0).is_some_and(name_char) {
                self.advance();
            }
            if !(self.peek(0) == Some('\\') && self.peek(1).is_some_and(name_start)) {
                return;
            }
        }
    }

    fn number(&mut self) {
        while let Some(c) = self.peek(0) {
            let exponent_sign = (c == '+' || c == '-') && matches!(self.chars.get(self.i - 1), Some('e' | 'E')) && !self.hexadecimal();
            if c.is_alphanumeric() || c == '_' || exponent_sign || (c == '.' && self.peek(1).is_some_and(|c| c.is_ascii_digit())) {
                self.advance();
            } else {
                return;
            }
        }
    }

    /// Whether the number being read is hexadecimal, where `e` is a digit rather than an exponent.
    fn hexadecimal(&self) -> bool {
        let mut start = self.i;
        while start > 0 && self.chars[start - 1].is_alphanumeric() {
            start -= 1;
        }
        self.chars[start..].starts_with(&['0', 'x']) || self.chars[start..].starts_with(&['0', 'X'])
    }

    /// A quoted string from its opening `quote` past its closing one. In double quotes and backticks, an
    /// interpolated `{$…}` is read through, strings and all, so a quote inside it doesn't end the string.
    fn quoted(&mut self, quote: char, line: usize) -> Result<()> {
        self.advance();
        loop {
            match self.advance() {
                None => bail!("line {line}: a string is never closed"),
                Some('\\') => {
                    self.advance();
                }
                Some(c) if c == quote => return Ok(()),
                Some('{') if quote != '\'' && self.peek(0) == Some('$') => self.interpolation(line)?,
                Some(_) => {}
            }
        }
    }

    /// The code of a `{$…}` interpolation, past its closing brace.
    fn interpolation(&mut self, line: usize) -> Result<()> {
        let mut depth = 1;
        while depth > 0 {
            match self.peek(0) {
                None => bail!("line {line}: a string is never closed"),
                Some(quote @ ('\'' | '"')) => self.quoted(quote, line)?,
                Some(c) => {
                    self.advance();
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// A heredoc or nowdoc, `<<<ID` (or `<<<"ID"`, `<<<'ID'`) to the line whose first text is `ID`; false, reading
    /// nothing, when `<<<` starts no heredoc.
    fn heredoc(&mut self, line: usize) -> Result<bool> {
        let mut at = self.i + "<<<".len();
        while self.chars.get(at).is_some_and(|c| *c == ' ' || *c == '\t') {
            at += 1;
        }
        let quote = self.chars.get(at).copied().filter(|c| *c == '"' || *c == '\'');
        if quote.is_some() {
            at += 1;
        }
        let from = at;
        while self.chars.get(at).copied().is_some_and(name_char) {
            at += 1;
        }
        if from == at {
            return Ok(false);
        }
        let label: String = self.chars[from..at].iter().collect();
        if let Some(quote) = quote {
            if self.chars.get(at) != Some(&quote) {
                return Ok(false);
            }
            at += 1;
        }
        if !matches!(self.chars.get(at), Some('\n' | '\r')) {
            return Ok(false);
        }
        while self.i < at {
            self.advance();
        }
        loop {
            // At the start of a line: is its first text the closing label?
            while self.peek(0).is_some_and(|c| c != '\n') {
                self.advance();
            }
            if self.advance().is_none() {
                bail!("line {line}: the heredoc {label} is never closed");
            }
            let mut offset = 0;
            while self.peek(offset).is_some_and(|c| c == ' ' || c == '\t') {
                offset += 1;
            }
            let closes = label.chars().enumerate().all(|(index, c)| self.peek(offset + index) == Some(c))
                && !self.peek(offset + label.chars().count()).is_some_and(name_char);
            if closes {
                for _ in 0..offset + label.chars().count() {
                    self.advance();
                }
                return Ok(true);
            }
        }
    }
}

/// The tokens of PHP `source`; an error, naming the line, for a comment, string or heredoc that never closes.
pub fn tokens(source: &str) -> Result<Vec<Token>> {
    let mut lexer = Lexer {
        chars: source.chars().collect(),
        i: 0,
        line: 1,
        doc: None,
        tokens: Vec::new(),
    };
    lexer.run()?;
    Ok(lexer.tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(source: &str) -> Vec<String> {
        tokens(source).unwrap().into_iter().map(|token| token.text).collect()
    }

    #[test]
    fn names_variables_strings_and_symbols_are_tokens() {
        assert_eq!(
            texts("<html><?php\nnamespace Acme\\Ledger; // note\n$x = \\Acme\\make('a\\'b', \"{$y[\"k\"]}\") ?-> z ?>tail"),
            [
                "namespace",
                "Acme\\Ledger",
                ";",
                "x",
                "=",
                "\\Acme\\make",
                "(",
                "'a\\'b'",
                ",",
                "\"{$y[\"k\"]}\"",
                ")",
                "?->",
                "z",
                ";"
            ]
        );
    }

    #[test]
    fn doc_comments_attach_to_the_next_token_and_attributes_are_not_comments() {
        let found = tokens("<?php\n/** @internal */\n#[Deprecated]\n# comment\nclass A {}").unwrap();
        assert_eq!(found[0].text, "#[");
        assert_eq!(found[0].doc.as_deref(), Some("/** @internal */"));
        assert_eq!(found[3].text, "class");
        assert_eq!(found[3].line, 5);
    }

    #[test]
    fn heredocs_and_numbers_are_kept_whole() {
        let found = texts("<?php\nconst A = <<<'EOT'\n  a } b\n  EOT;\nconst B = 1_000.5e-3 + 0xFE;");
        assert_eq!(found[3], "<<<'EOT'\n  a } b\n  EOT");
        assert_eq!(&found[8..], ["1_000.5e-3", "+", "0xFE", ";"]);
    }

    #[test]
    fn an_unclosed_string_is_an_error_naming_its_line() {
        assert_eq!(
            tokens("<?php\n\n$a = 'open").unwrap_err().to_string(),
            "line 3: a string is never closed"
        );
    }
}
