//! PHP source as tokens: names (qualified ones whole), variables, numbers,
//! strings (single- and double-quoted, heredocs, nowdocs and backticks, with
//! their decoded contents), doc comments, attribute openers and punctuation.
//! Other comments and whitespace are dropped, each token recording whether any
//! preceded it; text outside `<?php … ?>` is skipped, and `?>` ends a statement
//! as `;` would.

use anyhow::{Result, bail};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// An identifier, keyword or qualified name, as one token: `Route`, `\Foo\Bar`, `namespace\x`.
    Name,
    /// `$name`, its text including the `$`.
    Variable,
    Number,
    /// `'…'`, `"…"`, a heredoc or nowdoc, or a backtick command.
    String {
        interpolated: bool,
    },
    /// `/** … */`.
    DocComment,
    /// `#[`.
    AttributeOpen,
    /// An operator or punctuation, the longest that matches.
    Punct,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: Kind,
    /// Exactly as written (`?>` for the `;` it stands for).
    pub text: String,
    /// A string's decoded contents (escapes decoded as its quotes decode them, a heredoc's closing indentation removed,
    /// interpolations kept as written); otherwise the same as `text`.
    pub value: String,
    /// The 1-based line of its first byte.
    pub line: usize,
    /// Its byte offsets in the source.
    pub span: Range<usize>,
    /// Whether whitespace or a comment precedes it.
    pub spaced: bool,
}

impl Token {
    pub fn is(&self, punct: &str) -> bool {
        self.kind == Kind::Punct && self.text == punct
    }

    /// Whether it is the name `word`, compared as PHP compares keywords: without case.
    pub fn is_word(&self, word: &str) -> bool {
        self.kind == Kind::Name && self.text.eq_ignore_ascii_case(word)
    }
}

/// Operators and punctuation, longest first so the longest match wins.
const PUNCTUATION: &[&str] = &[
    "<<=", ">>=", "**=", "...", "<=>", "===", "!==", "??=", "?->", "++", "--", "->", "=>", "::", "==", "!=", "<>", "<=", ">=", "&&", "||",
    "??", "+=", "-=", "*=", "/=", ".=", "%=", "&=", "|=", "^=", "<<", ">>", "**", "+", "-", "*", "/", "%", "=", "<", ">", "!", ".", "(",
    ")", "[", "]", "{", "}", ",", ";", "?", ":", "&", "|", "^", "~", "@", "$", "\\",
];

fn name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

fn name_char(c: char) -> bool {
    name_start(c) || c.is_ascii_digit()
}

struct Lexer<'a> {
    source: &'a str,
    path: &'a str,
    at: usize,
    line: usize,
    tokens: Vec<Token>,
    spaced: bool,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.rest().chars().nth(offset)
    }

    /// Moves to byte `to`, counting the lines passed.
    fn advance_to(&mut self, to: usize) {
        self.line += self.source[self.at..to].matches('\n').count();
        self.at = to;
    }

    fn push(&mut self, kind: Kind, start: usize, line: usize, value: Option<String>) {
        let text = self.source[start..self.at].to_owned();
        self.tokens.push(Token {
            kind,
            value: value.unwrap_or_else(|| text.clone()),
            text,
            line,
            span: start..self.at,
            spaced: std::mem::take(&mut self.spaced),
        });
    }

    /// Skips text outside PHP tags, up to and past the next `<?php` or `<?=`.
    fn skip_html(&mut self) {
        let rest = self.rest();
        let found = rest.match_indices("<?").find_map(|(index, _)| {
            let after = &rest[index + 2..];
            if after.get(..3).is_some_and(|tag| tag.eq_ignore_ascii_case("php")) {
                let next = after[3..].chars().next();
                (next.is_none_or(char::is_whitespace)).then_some(index + 5)
            } else if after.starts_with('=') {
                Some(index + 3)
            } else {
                None
            }
        });
        self.advance_to(found.map_or(self.source.len(), |end| self.at + end));
        self.spaced = true;
    }

    fn run(mut self) -> Result<Vec<Token>> {
        self.skip_html();
        while let Some(c) = self.peek() {
            let (start, line) = (self.at, self.line);
            if c.is_whitespace() {
                self.advance_to(self.at + c.len_utf8());
                self.spaced = true;
            } else if self.rest().starts_with("?>") {
                self.at += 2;
                // The newline right after a closing tag belongs to it.
                if self.rest().starts_with('\n') {
                    self.advance_to(self.at + 1);
                } else if self.rest().starts_with("\r\n") {
                    self.advance_to(self.at + 2);
                }
                let text_end = start + 2;
                self.tokens.push(Token {
                    kind: Kind::Punct,
                    text: "?>".into(),
                    value: ";".into(),
                    line,
                    span: start..text_end,
                    spaced: std::mem::take(&mut self.spaced),
                });
                self.skip_html();
            } else if self.rest().starts_with("#[") {
                self.at += 2;
                self.push(Kind::AttributeOpen, start, line, None);
            } else if c == '#' || self.rest().starts_with("//") {
                self.line_comment();
            } else if self.rest().starts_with("/*") {
                self.block_comment(start, line)?;
            } else if c == '$' && self.peek_at(1).is_some_and(name_start) {
                self.at += 1;
                self.name_chars();
                self.push(Kind::Variable, start, line, None);
            } else if name_start(c) || (c == '\\' && self.peek_at(1).is_some_and(name_start)) {
                self.qualified_name();
                self.push(Kind::Name, start, line, None);
            } else if c.is_ascii_digit() || (c == '.' && self.peek_at(1).is_some_and(|d| d.is_ascii_digit())) {
                self.number();
                self.push(Kind::Number, start, line, None);
            } else if c == '\'' {
                let value = self.single_quoted(start, line)?;
                self.push(Kind::String { interpolated: false }, start, line, Some(value));
            } else if c == '"' || c == '`' {
                let (value, interpolated) = self.double_quoted(c, start, line)?;
                self.push(Kind::String { interpolated }, start, line, Some(value));
            } else if self.rest().starts_with("<<<") && self.heredoc_label().is_some() {
                let (value, interpolated) = self.heredoc(line)?;
                self.push(Kind::String { interpolated }, start, line, Some(value));
            } else {
                let punct = PUNCTUATION
                    .iter()
                    .find(|p| self.rest().starts_with(**p))
                    .map_or(c.len_utf8(), |p| p.len());
                self.at += punct;
                self.push(Kind::Punct, start, line, None);
            }
        }
        Ok(self.tokens)
    }

    fn name_chars(&mut self) {
        while let Some(c) = self.peek().filter(|c| name_char(*c)) {
            self.at += c.len_utf8();
        }
    }

    /// A name and the `\`-separated segments after it.
    fn qualified_name(&mut self) {
        if self.peek() == Some('\\') {
            self.at += 1;
        }
        self.name_chars();
        while self.peek() == Some('\\') && self.peek_at(1).is_some_and(name_start) {
            self.at += 1;
            self.name_chars();
        }
    }

    fn number(&mut self) {
        let rest = self.rest();
        let radix = rest.len() > 1 && rest.starts_with('0') && matches!(rest.as_bytes()[1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O');
        if radix {
            self.at += 2;
            while self.peek().is_some_and(|c| c.is_ascii_hexdigit() || c == '_') {
                self.at += 1;
            }
            return;
        }
        let mut seen_dot = false;
        while let Some(c) = self.peek() {
            match c {
                '0'..='9' | '_' => self.at += 1,
                '.' if !seen_dot && self.peek_at(1).is_some_and(|d| d.is_ascii_digit()) => {
                    seen_dot = true;
                    self.at += 1;
                }
                'e' | 'E' if self.peek_at(1).is_some_and(|d| d.is_ascii_digit() || d == '-' || d == '+') => {
                    self.at += 2;
                }
                _ => break,
            }
        }
    }

    fn line_comment(&mut self) {
        let rest = self.rest();
        // A line comment ends at the line's end or at a closing tag.
        let end = rest
            .char_indices()
            .find(|(index, c)| *c == '\n' || rest[*index..].starts_with("?>"))
            .map_or(rest.len(), |(index, _)| index);
        self.at += end;
        self.spaced = true;
    }

    fn block_comment(&mut self, start: usize, line: usize) -> Result<()> {
        let Some(end) = self.rest()[2..].find("*/") else {
            bail!("{}:{line}: unterminated comment", self.path);
        };
        let doc = self.rest().starts_with("/**") && self.rest()[3..].starts_with(char::is_whitespace);
        self.advance_to(self.at + 2 + end + 2);
        if doc {
            self.push(Kind::DocComment, start, line, None);
        }
        self.spaced = true;
        Ok(())
    }

    fn single_quoted(&mut self, start: usize, line: usize) -> Result<String> {
        let mut value = String::new();
        let mut chars = self.source[start + 1..].char_indices();
        while let Some((index, c)) = chars.next() {
            match c {
                '\'' => {
                    self.advance_to(start + 1 + index + 1);
                    return Ok(value);
                }
                '\\' => match chars.next() {
                    Some((_, next @ ('\'' | '\\'))) => value.push(next),
                    Some((_, next)) => {
                        value.push('\\');
                        value.push(next);
                    }
                    None => break,
                },
                _ => value.push(c),
            }
        }
        bail!("{}:{line}: unterminated string", self.path)
    }

    fn double_quoted(&mut self, quote: char, start: usize, line: usize) -> Result<(String, bool)> {
        let body = &self.source[start + 1..];
        let end = closing_quote(body, quote);
        let Some(end) = end else {
            bail!("{}:{line}: unterminated string", self.path);
        };
        let (value, interpolated) = decode(&body[..end], Some(quote));
        self.advance_to(start + 1 + end + 1);
        Ok((value, interpolated))
    }

    /// The label of a heredoc or nowdoc starting here, and whether it is a nowdoc.
    fn heredoc_label(&self) -> Option<(String, bool, usize)> {
        let rest = &self.rest()[3..];
        let trimmed = rest.trim_start_matches([' ', '\t']);
        let skipped = rest.len() - trimmed.len();
        let opener = trimmed.chars().next()?;
        let (nowdoc, quote, body) = match opener {
            '\'' => (true, 1, &trimmed[1..]),
            '"' => (false, 1, &trimmed[1..]),
            _ => (false, 0, trimmed),
        };
        let label: String = body.chars().take_while(|c| name_char(*c)).collect();
        if label.is_empty() || !label.starts_with(name_start) {
            return None;
        }
        let after = &body[label.len()..];
        // A quoted label is closed by the quote it opened with.
        let after = match quote {
            0 => after,
            _ => after.strip_prefix(opener)?,
        };
        if !(after.starts_with('\n') || after.starts_with("\r\n")) {
            return None;
        }
        let newline = if after.starts_with('\n') { 1 } else { 2 };
        Some((label.clone(), nowdoc, 3 + skipped + quote * 2 + label.len() + newline))
    }

    fn heredoc(&mut self, line: usize) -> Result<(String, bool)> {
        let (label, nowdoc, opening) = self.heredoc_label().expect("checked by the caller");
        let body_start = self.at + opening;
        let body = &self.source[body_start..];
        // The closing label is the first line that, indentation aside, starts with it and continues with no name
        // character.
        let mut offset = 0;
        let mut closing = None;
        for text in body.split_inclusive('\n') {
            let content = text.trim_start_matches([' ', '\t']);
            if let Some(after) = content.strip_prefix(label.as_str())
                && !after.starts_with(name_char)
            {
                closing = Some((offset, text.len() - content.len()));
                break;
            }
            offset += text.len();
        }
        let Some((offset, indentation)) = closing else {
            bail!("{}:{line}: unterminated heredoc <<<{label}", self.path);
        };
        let raw = body[..offset].strip_suffix('\n').unwrap_or(&body[..offset]);
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let lines: Vec<&str> = raw
            .split('\n')
            .map(|text| {
                let removable = text.len() - text.trim_start_matches([' ', '\t']).len();
                &text[removable.min(indentation)..]
            })
            .collect();
        let joined = lines.join("\n");
        let (value, interpolated) = if nowdoc { (joined, false) } else { decode(&joined, None) };
        self.advance_to(body_start + offset + indentation + label.len());
        Ok((value, interpolated))
    }
}

/// The offset in `body` of the `quote` that closes a double-quoted string, past escapes and the strings nested in its
/// `{$…}` interpolations.
fn closing_quote(body: &str, quote: char) -> Option<usize> {
    let mut chars = body.char_indices().peekable();
    // The braces open in the current `{$…}` interpolation.
    let mut depth = 0usize;
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' if depth == 0 => {
                chars.next();
            }
            '{' if depth == 0 && chars.peek().is_some_and(|(_, next)| *next == '$') => depth = 1,
            '{' if depth > 0 => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '"' | '\'' if depth > 0 => {
                // A string inside an interpolation: skip to its own closing quote.
                let offset = index + 1;
                let nested = if c == '"' {
                    closing_quote(&body[offset..], '"')?
                } else {
                    body[offset..]
                        .char_indices()
                        .scan(false, |escaped, (i, ch)| {
                            let found = !*escaped && ch == '\'';
                            *escaped = !*escaped && ch == '\\';
                            Some((i, found))
                        })
                        .find(|(_, found)| *found)?
                        .0
                };
                let resume = offset + nested + 1;
                while chars.peek().is_some_and(|(i, _)| *i < resume) {
                    chars.next();
                }
            }
            c if c == quote && depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

/// Decodes a double-quoted string's or heredoc's escapes; `quote` is the quote that `\` may escape. Interpolations are
/// kept as written; the second value says whether there are any.
fn decode(raw: &str, quote: Option<char>) -> (String, bool) {
    let mut value = String::new();
    let mut interpolated = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => value.push('\n'),
                Some('t') => value.push('\t'),
                Some('r') => value.push('\r'),
                Some('v') => value.push('\u{b}'),
                Some('e') => value.push('\u{1b}'),
                Some('f') => value.push('\u{c}'),
                Some('0') => value.push('\0'),
                Some('\\') => value.push('\\'),
                Some('$') => value.push('$'),
                Some(next) if Some(next) == quote => value.push(next),
                Some(next) => {
                    value.push('\\');
                    value.push(next);
                }
                None => value.push('\\'),
            },
            '$' if chars.peek().is_some_and(|n| name_start(*n) || *n == '{') => {
                interpolated = true;
                value.push(c);
            }
            '{' if chars.peek() == Some(&'$') => {
                interpolated = true;
                value.push(c);
            }
            _ => value.push(c),
        }
    }
    (value, interpolated)
}

/// The tokens of PHP `source`; an unterminated string, comment or heredoc is an error naming `path` and its line.
pub fn lex(source: &str, path: &str) -> Result<Vec<Token>> {
    Lexer {
        source,
        path,
        at: 0,
        line: 1,
        tokens: Vec::new(),
        spaced: false,
    }
    .run()
}

#[cfg(test)]
mod tests {
    use super::{Kind, lex};

    fn kinds(source: &str) -> Vec<(Kind, String, String)> {
        lex(source, "test.php")
            .unwrap()
            .into_iter()
            .map(|token| (token.kind, token.text, token.value))
            .collect()
    }

    #[test]
    fn malformed_tags_and_heredoc_labels_dont_panic() {
        // `<?` before multibyte text isn't an opening tag.
        assert!(kinds("<p><?éé</p><?php echo 1;").iter().any(|(_, text, _)| text == "echo"));
        // A quoted heredoc label that's never closed, at the end of the file or by another character.
        for source in ["<?php $x = <<<'END", "<?php $x = <<<'END\"\nEND;\n", "<?php $x = <<<\"END"] {
            let _ = lex(source, "test.php");
        }
        assert!(lex("<?php $x = <<<'END'\nbody\nEND;\n", "test.php").is_ok());
    }

    #[test]
    fn reads_names_variables_strings_and_punctuation() {
        let tokens = lex(
            "<html><?php\nuse Illuminate\\Support\\Facades\\Route;\n\n// a comment\nRoute::get('/users/{id}', [\\App\\Http\\UserController::class, \"show\"])?->name(\"users.$id\");\n",
            "routes/web.php",
        )
        .unwrap();
        let shown: Vec<&str> = tokens.iter().map(|token| token.text.as_str()).collect();
        assert_eq!(
            shown,
            [
                "use",
                "Illuminate\\Support\\Facades\\Route",
                ";",
                "Route",
                "::",
                "get",
                "(",
                "'/users/{id}'",
                ",",
                "[",
                "\\App\\Http\\UserController",
                "::",
                "class",
                ",",
                "\"show\"",
                "]",
                ")",
                "?->",
                "name",
                "(",
                "\"users.$id\"",
                ")",
                ";"
            ]
        );
        assert_eq!(tokens[3].line, 5);
        assert!(tokens[3].spaced);
        assert!(!tokens[4].spaced);
        assert_eq!(tokens[7].value, "/users/{id}");
        assert_eq!(tokens[20].kind, Kind::String { interpolated: true });
        assert_eq!(tokens[14].kind, Kind::String { interpolated: false });
        assert_eq!(&"<html><?php\nuse"[tokens[0].span.clone()], "use");
    }

    #[test]
    fn decodes_escapes_heredocs_and_nowdocs() {
        let source = "<?php\n$a = 'it\\'s \\n';\n$b = \"tab\\there \\$x {$y}\";\n$c = <<<SQL\n    select *\n      from users\n    SQL;\n$d = <<<'EOT'\n  raw $x\n  EOT;\n";
        let strings: Vec<(Kind, String)> = lex(source, "a.php")
            .unwrap()
            .into_iter()
            .filter(|t| matches!(t.kind, Kind::String { .. }))
            .map(|t| (t.kind, t.value))
            .collect();
        assert_eq!(
            strings,
            [
                (Kind::String { interpolated: false }, "it's \\n".to_owned()),
                (Kind::String { interpolated: true }, "tab\there $x {$y}".to_owned()),
                (Kind::String { interpolated: false }, "select *\n  from users".to_owned()),
                (Kind::String { interpolated: false }, "raw $x".to_owned()),
            ]
        );
    }

    #[test]
    fn keeps_doc_comments_and_attributes_and_skips_html() {
        let shown = kinds("<?php /** Docs */ #[Attr] /* plain */ # hash\nfoo(); ?>\n<p>html</p><?= $x ?>");
        assert_eq!(
            shown,
            [
                (Kind::DocComment, "/** Docs */".into(), "/** Docs */".into()),
                (Kind::AttributeOpen, "#[".into(), "#[".into()),
                (Kind::Name, "Attr".into(), "Attr".into()),
                (Kind::Punct, "]".into(), "]".into()),
                (Kind::Name, "foo".into(), "foo".into()),
                (Kind::Punct, "(".into(), "(".into()),
                (Kind::Punct, ")".into(), ")".into()),
                (Kind::Punct, ";".into(), ";".into()),
                (Kind::Punct, "?>".into(), ";".into()),
                (Kind::Variable, "$x".into(), "$x".into()),
                (Kind::Punct, "?>".into(), ";".into()),
            ]
        );
        assert!(
            lex("<?php 'open", "a.php")
                .unwrap_err()
                .to_string()
                .contains("a.php:1: unterminated string")
        );
        assert!(lex("<?php\n/* open", "a.php").unwrap_err().to_string().contains("a.php:2"));
    }

    #[test]
    fn a_string_nested_in_an_interpolation_does_not_end_it() {
        let shown = kinds("<?php \"lsn {$this->escape(\"{$wait}s\")} ok\";");
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].2, "lsn {$this->escape(\"{$wait}s\")} ok");
    }

    #[test]
    fn reads_numbers_and_longest_operators() {
        let shown: Vec<String> = kinds("<?php 1_000 0x1F 1.5e3 .5 $a ??= $b <=> $c ... ?-> **=")
            .into_iter()
            .map(|(_, text, _)| text)
            .collect();
        assert_eq!(
            shown,
            ["1_000", "0x1F", "1.5e3", ".5", "$a", "??=", "$b", "<=>", "$c", "...", "?->", "**="]
        );
    }
}
