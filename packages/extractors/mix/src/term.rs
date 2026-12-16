//! Elixir literals as `mix.lock` and a `mix.exs` dependency list write them:
//! maps, tuples, lists, keyword lists, atoms, strings, numbers and booleans.
//! Anything else (a function call, an operator: `Mix.env() == :dev`) is read
//! past as [`Term::Expression`], so one dynamic option doesn't hide the rest.

use anyhow::{Result, bail};

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    /// A map (`%{"jason" => …}`), its keys and values in order.
    Map(Vec<(Term, Term)>),
    /// A tuple (`{:jason, "~> 1.4"}`).
    Tuple(Vec<Term>),
    /// A list; a keyword item (`only: :test`) is a two-element tuple of an atom and its value, as in Elixir.
    List(Vec<Term>),
    /// An atom, without its colon (`test` for `:test`).
    Atom(String),
    /// A string's contents.
    String(String),
    /// A number, as written.
    Number(String),
    /// Code that isn't a literal, as written.
    Expression(String),
}

impl Term {
    /// The atom it is, without its colon.
    pub fn atom(&self) -> Option<&str> {
        match self {
            Term::Atom(atom) => Some(atom),
            _ => None,
        }
    }

    /// The string it is.
    pub fn string(&self) -> Option<&str> {
        match self {
            Term::String(string) => Some(string),
            _ => None,
        }
    }

    /// A keyword list's value for `key`.
    pub fn get(&self, key: &str) -> Option<&Term> {
        let Term::List(items) = self else {
            return None;
        };
        items.iter().find_map(|item| match item {
            Term::Tuple(pair) if pair.len() == 2 && pair[0].atom() == Some(key) => Some(&pair[1]),
            _ => None,
        })
    }
}

pub(crate) struct Parser<'a> {
    text: &'a str,
    pub at: usize,
}

fn atom_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '?' | '!' | '@')
}

impl<'a> Parser<'a> {
    pub fn new(text: &'a str, at: usize) -> Self {
        Self { text, at }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// The line `at` is on, for errors.
    pub fn line(&self) -> usize {
        self.text[..self.at].matches('\n').count() + 1
    }

    /// Skips whitespace and `#` comments.
    fn space(&mut self) {
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            self.at += rest.len() - trimmed.len();
            if trimmed.starts_with('#') {
                self.at += trimmed.find('\n').unwrap_or(trimmed.len());
            } else {
                return;
            }
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.space();
        self.rest().chars().next()
    }

    fn eat(&mut self, token: &str) -> bool {
        self.space();
        if self.rest().starts_with(token) {
            self.at += token.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        if !self.eat(token) {
            bail!("line {}: expected `{token}`", self.line());
        }
        Ok(())
    }

    fn quoted(&mut self) -> Result<String> {
        let line = self.line();
        self.at += 1;
        let mut value = String::new();
        let mut chars = self.rest().char_indices();
        while let Some((offset, c)) = chars.next() {
            match c {
                '"' => {
                    self.at += offset + 1;
                    return Ok(value);
                }
                '\\' => match chars.next() {
                    Some((_, 'n')) => value.push('\n'),
                    Some((_, 't')) => value.push('\t'),
                    Some((_, escaped)) => value.push(escaped),
                    None => break,
                },
                c => value.push(c),
            }
        }
        bail!("line {line}: unterminated string")
    }

    /// A keyword key (`only:`, `"bandit":`) at the cursor, consumed; else nothing is consumed.
    fn keyword(&mut self) -> Result<Option<String>> {
        self.space();
        let start = self.at;
        let key = if self.rest().starts_with('"') {
            self.quoted()?
        } else {
            let name: String = self.rest().chars().take_while(|c| atom_char(*c)).collect();
            if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
                return Ok(None);
            }
            self.at += name.len();
            name
        };
        let rest = self.rest();
        if rest.starts_with(':') && rest[1..].starts_with(|c: char| c.is_whitespace()) {
            self.at += 1;
            Ok(Some(key))
        } else {
            self.at = start;
            Ok(None)
        }
    }

    /// Items up to `close`, each a keyword pair or a term. In a tuple, trailing keyword pairs are one keyword list
    /// (`{:esbuild, "~> 0.8", runtime: false}` is `{:esbuild, "~> 0.8", [runtime: false]}`), as in Elixir.
    fn items(&mut self, close: &str) -> Result<Vec<Term>> {
        let tuple = close == "}";
        let mut items = vec![];
        let mut keywords = vec![];
        loop {
            if self.eat(close) {
                break;
            }
            if let Some(key) = self.keyword()? {
                keywords.push(Term::Tuple(vec![Term::Atom(key), self.term()?]));
            } else if keywords.is_empty() || !tuple {
                items.push(self.term()?);
            } else {
                bail!("line {}: a value after keyword pairs", self.line());
            }
            if !tuple {
                items.append(&mut keywords);
            }
            if !self.eat(",") {
                self.expect(close)?;
                break;
            }
        }
        if !keywords.is_empty() {
            items.push(Term::List(keywords));
        }
        Ok(items)
    }

    pub fn term(&mut self) -> Result<Term> {
        self.space();
        let start = self.at;
        let term = self.value()?;
        // A literal that an operator continues (`"a" <> "b"`, `:dev in envs`) is an expression after all.
        if !matches!(term, Term::Expression(_)) && !self.at_boundary() {
            self.expression()?;
            return Ok(Term::Expression(self.text[start..self.at].trim().to_owned()));
        }
        Ok(term)
    }

    /// One value, without looking at what follows it.
    pub fn value(&mut self) -> Result<Term> {
        let Some(c) = self.peek() else {
            bail!("line {}: expected a value, found the end", self.line());
        };
        let term = match c {
            '%' if self.rest().starts_with("%{") => {
                self.at += 2;
                let mut entries = vec![];
                loop {
                    if self.eat("}") {
                        break;
                    }
                    let entry = match self.keyword()? {
                        Some(key) => (Term::Atom(key), self.term()?),
                        None => {
                            let key = self.term()?;
                            self.expect("=>")?;
                            (key, self.term()?)
                        }
                    };
                    entries.push(entry);
                    if !self.eat(",") {
                        self.expect("}")?;
                        break;
                    }
                }
                Term::Map(entries)
            }
            '{' => {
                self.at += 1;
                Term::Tuple(self.items("}")?)
            }
            '[' => {
                self.at += 1;
                Term::List(self.items("]")?)
            }
            '"' => Term::String(self.quoted()?),
            ':' if self.rest()[1..].starts_with('"') => {
                self.at += 1;
                Term::Atom(self.quoted()?)
            }
            ':' if self.rest()[1..].starts_with(atom_char) => {
                let name: String = self.rest()[1..].chars().take_while(|c| atom_char(*c)).collect();
                self.at += 1 + name.len();
                Term::Atom(name)
            }
            c if c.is_ascii_digit() => {
                let number: String = self
                    .rest()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
                    .collect();
                self.at += number.len();
                Term::Number(number)
            }
            _ => {
                let word: String = self.rest().chars().take_while(|c| atom_char(*c)).collect();
                let after = &self.rest()[word.len()..];
                let ends = after.trim_start().starts_with([',', ']', '}', ')']) || after.trim_start().is_empty();
                match word.as_str() {
                    "true" | "false" | "nil" if ends => {
                        self.at += word.len();
                        Term::Atom(word)
                    }
                    _ => self.expression()?,
                }
            }
        };
        Ok(term)
    }

    fn at_boundary(&mut self) -> bool {
        let rest = self.rest().trim_start();
        rest.is_empty() || rest.starts_with([',', ']', '}', ')']) || rest.starts_with("=>") || rest.starts_with('#')
    }

    /// Code up to the next `,` or closing bracket outside brackets and strings.
    fn expression(&mut self) -> Result<Term> {
        let start = self.at;
        let mut depth = 0usize;
        let line = self.line();
        while let Some(c) = self.rest().chars().next() {
            match c {
                '"' => {
                    self.quoted()?;
                    continue;
                }
                '#' => {
                    self.space();
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => break,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => break,
                '=' if depth == 0 && self.rest().starts_with("=>") => break,
                _ => {}
            }
            self.at += c.len_utf8();
        }
        if self.at == start {
            bail!("line {line}: expected a value");
        }
        Ok(Term::Expression(self.text[start..self.at].trim().to_owned()))
    }
}

/// The one term `text` holds.
pub(crate) fn parse(text: &str) -> Result<Term> {
    let mut parser = Parser::new(text, 0);
    let term = parser.term()?;
    parser.space();
    if parser.at < text.len() {
        bail!("line {}: unexpected text after the value", parser.line());
    }
    Ok(term)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_maps_tuples_keywords_and_atoms() {
        let term = parse(r#"%{"a": {:hex, :a, "1.0.0", [only: [:dev, :test], optional: false]}, "b" => [:"quoted-atom", 12]}"#).unwrap();
        let Term::Map(entries) = term else { panic!() };
        assert_eq!(entries[0].0, Term::Atom("a".into()));
        let Term::Tuple(tuple) = &entries[0].1 else { panic!() };
        assert_eq!(tuple[2], Term::String("1.0.0".into()));
        assert_eq!(
            tuple[3].get("only"),
            Some(&Term::List(vec![Term::Atom("dev".into()), Term::Atom("test".into())]))
        );
        assert_eq!(tuple[3].get("optional"), Some(&Term::Atom("false".into())));
        assert_eq!(entries[1].0, Term::String("b".into()));
    }

    #[test]
    fn code_is_read_past_as_an_expression() {
        let term =
            parse("[{:esbuild, \"~> 0.8\", runtime: Mix.env() == :dev}, # a comment, with a comma\n {:phoenix, \"~> 1.7\"}]").unwrap();
        let Term::List(items) = term else { panic!() };
        assert_eq!(items.len(), 2);
        let Term::Tuple(esbuild) = &items[0] else { panic!() };
        assert_eq!(esbuild[2].get("runtime"), Some(&Term::Expression("Mix.env() == :dev".into())));
    }
}
