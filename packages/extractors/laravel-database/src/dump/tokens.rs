//! SQL tokens, without comments and whitespace, and reading names, parenthesized lists and statements from them.

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Word,
    /// A quoted name: `` `users` `` or `"users"`.
    Quoted,
    String,
    Number,
    Punct,
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub(super) kind: Kind,
    pub(super) text: String,
    pub(super) line: usize,
}

impl Token {
    pub(super) fn is(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.text.eq_ignore_ascii_case(word)
    }

    pub(super) fn punct(&self, punct: &str) -> bool {
        self.kind == Kind::Punct && self.text == punct
    }

    /// A name, quoted or not.
    pub(super) fn name(&self) -> Option<&str> {
        matches!(self.kind, Kind::Word | Kind::Quoted).then_some(self.text.as_str())
    }
}

/// SQL tokens, without comments and whitespace.
pub(super) fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let (mut at, mut line) = (0, 1);
    while at < chars.len() {
        let c = chars[at];
        let start_line = line;
        if c == '\n' {
            line += 1;
            at += 1;
        } else if c.is_whitespace() {
            at += 1;
        } else if c == '-' && chars.get(at + 1) == Some(&'-') || c == '#' {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if c == '/' && chars.get(at + 1) == Some(&'*') {
            at += 2;
            while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
                if chars[at] == '\n' {
                    line += 1;
                }
                at += 1;
            }
            at += 2;
        } else if matches!(c, '\'' | '`' | '"') {
            let mut text = String::new();
            at += 1;
            while at < chars.len() {
                let d = chars[at];
                if d == '\\' && c == '\'' {
                    if let Some(next) = chars.get(at + 1) {
                        text.push(*next);
                    }
                    at += 2;
                    continue;
                }
                if d == c {
                    if chars.get(at + 1) == Some(&c) {
                        text.push(c);
                        at += 2;
                        continue;
                    }
                    at += 1;
                    break;
                }
                if d == '\n' {
                    line += 1;
                }
                text.push(d);
                at += 1;
            }
            let kind = if c == '\'' { Kind::String } else { Kind::Quoted };
            tokens.push(Token {
                kind,
                text,
                line: start_line,
            });
        } else if c.is_ascii_digit() || (c == '-' && chars.get(at + 1).is_some_and(char::is_ascii_digit)) {
            let start = at;
            at += 1;
            while at < chars.len() && (chars[at].is_ascii_digit() || chars[at] == '.') {
                at += 1;
            }
            tokens.push(Token {
                kind: Kind::Number,
                text: chars[start..at].iter().collect(),
                line,
            });
        } else if c.is_alphanumeric() || c == '_' || c == '$' {
            let start = at;
            while at < chars.len() && (chars[at].is_alphanumeric() || matches!(chars[at], '_' | '$')) {
                at += 1;
            }
            tokens.push(Token {
                kind: Kind::Word,
                text: chars[start..at].iter().collect(),
                line,
            });
        } else {
            let text = if c == ':' && chars.get(at + 1) == Some(&':') {
                at += 2;
                "::".to_owned()
            } else {
                at += 1;
                c.to_string()
            };
            tokens.push(Token {
                kind: Kind::Punct,
                text,
                line,
            });
        }
    }
    tokens
}
/// Splits tokens into statements at top-level semicolons.
pub(super) fn statements(tokens: Vec<Token>) -> Vec<Vec<Token>> {
    let mut statements = Vec::new();
    let mut current = Vec::new();
    for token in tokens {
        if token.punct(";") {
            if !current.is_empty() {
                statements.push(std::mem::take(&mut current));
            }
        } else {
            current.push(token);
        }
    }
    if !current.is_empty() {
        statements.push(current);
    }
    statements
}
/// A name a statement gives, and the schema it qualifies it with: `public.users`, or `users` alone.
pub(super) struct Object {
    pub(super) schema: Option<String>,
    pub(super) name: String,
}

impl Object {
    /// Its name, when it is in the dump's default schema `default` or unqualified: another schema's table of the same
    /// name is another table.
    pub(super) fn local(self, default: Option<&str>) -> Option<String> {
        match (self.schema.as_deref(), default) {
            (None, _) => Some(self.name),
            (Some(schema), Some(default)) if schema.eq_ignore_ascii_case(default) => Some(self.name),
            _ => None,
        }
    }
}

/// A name, possibly qualified: `users`, `public.users`, `` `app`.`users` ``. A database's name before a schema's is left
/// out.
pub(super) fn object(tokens: &[Token], at: &mut usize) -> Option<Object> {
    let mut object = Object {
        schema: None,
        name: tokens.get(*at)?.name()?.to_owned(),
    };
    *at += 1;
    while tokens.get(*at).is_some_and(|t| t.punct(".")) {
        let name = tokens.get(*at + 1)?.name()?.to_owned();
        object.schema = Some(std::mem::replace(&mut object.name, name));
        *at += 2;
    }
    Some(object)
}

/// The tokens inside the parentheses that open at `at`, split at top-level commas; `at` moves past them.
pub(super) fn group(tokens: &[Token], at: &mut usize) -> Option<Vec<Vec<Token>>> {
    if !tokens.get(*at)?.punct("(") {
        return None;
    }
    let mut depth = 0;
    let mut items = vec![Vec::new()];
    while let Some(token) = tokens.get(*at) {
        *at += 1;
        if token.punct("(") {
            depth += 1;
            if depth == 1 {
                continue;
            }
        } else if token.punct(")") {
            depth -= 1;
            if depth == 0 {
                return Some(items.into_iter().filter(|i| !i.is_empty()).collect());
            }
        } else if token.punct(",") && depth == 1 {
            items.push(Vec::new());
            continue;
        }
        items.last_mut()?.push(token.clone());
    }
    None
}

/// The names of a column list: `(id)`, `` (`team_id`, `user_id`) ``, ignoring lengths and orders.
pub(super) fn names(tokens: &[Token], at: &mut usize) -> Option<Vec<String>> {
    Some(
        group(tokens, at)?
            .iter()
            .filter_map(|item| item.first()?.name().map(str::to_owned))
            .collect(),
    )
}
