//! What PHP expressions written as literals mean, and the classes names resolve to.
//!
//! [`Scope::literal`] evaluates the expressions route files and migrations write as data: strings (interpolating
//! the variables it knows), numbers, `true`, `false` and `null`, arrays, `Foo::class`, `__DIR__`, `.`
//! concatenation and a negated number. Anything else (a call, a constant, an unknown variable) has no literal value,
//! and the caller says so rather than guessing.

use crate::syntax::{ExprKind, Stmt, StmtKind};
use crate::{Expr, last_segment};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    String(String),
    /// A number as written.
    Number(String),
    Bool(bool),
    Null,
    /// An array's items: each one's key, if written, and its value.
    Array(Vec<(Option<Literal>, Literal)>),
}

impl Literal {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Literal::String(value) => Some(value),
            _ => None,
        }
    }

    /// A string, a number or a boolean as PHP converts it to a string.
    pub fn to_text(&self) -> Option<String> {
        match self {
            Literal::String(value) | Literal::Number(value) => Some(value.clone()),
            Literal::Bool(true) => Some("1".into()),
            Literal::Bool(false) | Literal::Null => Some(String::new()),
            Literal::Array(_) => None,
        }
    }

    /// A string, or each string of a list, as `(array) $value` and Laravel's variadic arguments read them.
    pub fn strings(&self) -> Option<Vec<String>> {
        match self {
            Literal::Array(items) => items.iter().map(|(_, value)| value.to_text()).collect(),
            other => other.to_text().map(|value| vec![value]),
        }
    }

    /// An array's value at string `key`.
    pub fn get(&self, key: &str) -> Option<&Literal> {
        match self {
            Literal::Array(items) => items
                .iter()
                .rev()
                .find(|(k, _)| k.as_ref().and_then(Literal::to_text).as_deref() == Some(key))
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// As PHP would write it: `'web'`, `['auth', 'verified']`, `true`.
    pub fn display(&self) -> String {
        match self {
            Literal::String(value) => format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'")),
            Literal::Number(value) => value.clone(),
            Literal::Bool(value) => value.to_string(),
            Literal::Null => "null".into(),
            Literal::Array(items) => {
                let shown: Vec<String> = items
                    .iter()
                    .map(|(key, value)| match key {
                        Some(key) => format!("{} => {}", key.display(), value.display()),
                        None => value.display(),
                    })
                    .collect();
                format!("[{}]", shown.join(", "))
            }
        }
    }
}

/// The namespace a file declares and the classes it imports, which resolve the names it writes.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub namespace: String,
    /// Each import's alias, lowercased as PHP compares them, and the class it names.
    pub imports: BTreeMap<String, String>,
}

impl Names {
    /// The namespace and imports of a file's top-level statements (or the first namespace block's).
    pub fn of(statements: &[Stmt]) -> Self {
        let mut names = Names::default();
        for statement in statements {
            match &statement.kind {
                StmtKind::Namespace { name, body } => {
                    names.namespace = name.trim_start_matches('\\').to_owned();
                    if let Some(body) = body {
                        let inner = Names::of(body);
                        names.imports.extend(inner.imports);
                    }
                }
                StmtKind::Use(imports) => {
                    for (name, alias) in imports {
                        names.imports.insert(alias.to_ascii_lowercase(), name.clone());
                    }
                }
                _ => {}
            }
        }
        names
    }

    /// The fully qualified class a name written in the file means, without a leading `\`: an import's, the file's
    /// namespace's, or the global one's. `self`, `static` and `parent` stay as they are.
    pub fn resolve(&self, name: &str) -> String {
        if let Some(absolute) = name.strip_prefix('\\') {
            return absolute.to_owned();
        }
        if matches!(name.to_ascii_lowercase().as_str(), "self" | "static" | "parent") {
            return name.to_owned();
        }
        if let Some(relative) = name.strip_prefix("namespace\\") {
            return self.qualify(relative);
        }
        let (first, rest) = name.split_once('\\').map_or((name, None), |(first, rest)| (first, Some(rest)));
        match (self.imports.get(&first.to_ascii_lowercase()), rest) {
            (Some(import), Some(rest)) => format!("{import}\\{rest}"),
            (Some(import), None) => import.clone(),
            (None, _) => self.qualify(name),
        }
    }

    fn qualify(&self, name: &str) -> String {
        if self.namespace.is_empty() {
            name.to_owned()
        } else {
            format!("{}\\{name}", self.namespace)
        }
    }

    /// Whether `name` resolves to `class` or is its short name with nothing imported under it (a facade's alias:
    /// `Route` is `Illuminate\Support\Facades\Route` with or without its import).
    pub fn is(&self, name: &str, class: &str) -> bool {
        if self.resolve(name).eq_ignore_ascii_case(class) {
            return true;
        }
        let short = last_segment(class);
        name.trim_start_matches('\\').eq_ignore_ascii_case(short) && !self.imports.contains_key(&short.to_ascii_lowercase())
    }
}

/// What expressions are read in: the file's names, the variables bound to literals, and the file's directory.
pub struct Scope<'a> {
    pub names: &'a Names,
    pub variables: &'a BTreeMap<String, Literal>,
    /// The repository-relative directory of the file, which `__DIR__` is.
    pub directory: &'a str,
}

impl Scope<'_> {
    /// The literal value of `expr`, if it is written as one (see the module's documentation).
    pub fn literal(&self, expr: &Expr) -> Option<Literal> {
        match &expr.kind {
            ExprKind::String { value, interpolated } => {
                if *interpolated {
                    self.interpolate(value).map(Literal::String)
                } else {
                    Some(Literal::String(value.clone()))
                }
            }
            ExprKind::Number(value) => Some(Literal::Number(value.replace('_', ""))),
            ExprKind::Name(name) => match name.to_ascii_lowercase().as_str() {
                "true" => Some(Literal::Bool(true)),
                "false" => Some(Literal::Bool(false)),
                "null" => Some(Literal::Null),
                "__dir__" => Some(Literal::String(self.directory.to_owned())),
                _ => None,
            },
            ExprKind::Variable(name) => self.variables.get(name).cloned(),
            ExprKind::Array(items) => items
                .iter()
                .map(|item| {
                    if item.spread {
                        return None;
                    }
                    let key = match &item.key {
                        Some(key) => Some(self.literal(key)?),
                        None => None,
                    };
                    Some((key, self.literal(&item.value)?))
                })
                .collect::<Option<Vec<_>>>()
                .map(Literal::Array),
            ExprKind::ClassConstant { class, name } if name.eq_ignore_ascii_case("class") => match &class.kind {
                ExprKind::Name(class) => Some(Literal::String(self.names.resolve(class))),
                _ => None,
            },
            ExprKind::Binary { op, left, right } if op == "." => {
                let (left, right) = (self.literal(left)?.to_text()?, self.literal(right)?.to_text()?);
                Some(Literal::String(left + &right))
            }
            ExprKind::Unary { op, operand } if op == "-" => match self.literal(operand)? {
                Literal::Number(number) => Some(Literal::Number(format!("-{number}"))),
                _ => None,
            },
            _ => None,
        }
    }

    /// A class name written as `Foo::class` or as a string, resolved.
    pub fn class(&self, expr: &Expr) -> Option<String> {
        match &expr.kind {
            ExprKind::ClassConstant { class, name } if name.eq_ignore_ascii_case("class") => match &class.kind {
                ExprKind::Name(class) => Some(self.names.resolve(class)),
                _ => None,
            },
            ExprKind::String {
                value,
                interpolated: false,
            } => Some(value.trim_start_matches('\\').to_owned()),
            _ => None,
        }
    }

    /// A double-quoted string's value with `$name` and `{$name}` replaced by the variables' values; `None` when it
    /// interpolates anything else.
    fn interpolate(&self, value: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = value;
        while let Some(index) = rest.find(['$', '{']) {
            out.push_str(&rest[..index]);
            let after = &rest[index..];
            let (name, length) = if let Some(braced) = after.strip_prefix("{$") {
                let end = braced.find('}')?;
                (&braced[..end], end + 3)
            } else if let Some(plain) = after.strip_prefix('$') {
                let length = plain.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(plain.len());
                if length == 0 {
                    out.push('$');
                    rest = plain;
                    continue;
                }
                // `$user->name` and `$items[0]` interpolate more than a variable.
                if plain[length..].starts_with("->") || plain[length..].starts_with('[') {
                    return None;
                }
                (&plain[..length], length + 1)
            } else {
                out.push('{');
                rest = &after[1..];
                continue;
            };
            if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return None;
            }
            out.push_str(&self.variables.get(name)?.to_text()?);
            rest = &after[length..];
        }
        out.push_str(rest);
        Some(out)
    }
}

/// `path` as a repository-relative path, with `.` and `..` segments resolved; `None` when it leaves the repository.
pub fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::{Literal, Names, Scope, normalize};
    use crate::syntax::{StmtKind, parse};
    use std::collections::BTreeMap;

    fn first(source: &str) -> (Names, crate::Expr) {
        let statements = parse(source, "a.php").unwrap();
        let names = Names::of(&statements);
        let expr = statements
            .into_iter()
            .rev()
            .find_map(|s| match s.kind {
                StmtKind::Expr(expr) => Some(expr),
                _ => None,
            })
            .unwrap();
        (names, expr)
    }

    #[test]
    fn evaluates_literals_and_resolves_names() {
        let (names, expr) = first(
            "<?php\nnamespace App\\Http;\nuse Illuminate\\Support\\Facades\\Route as R;\nuse App\\Models\\{User, Team as Group};\n[\"/users/{$id}\", __DIR__.'/../routes/auth.php', User::class, Group::class, \\Foo::class, Bar::class, -5, ['a' => true, 'b' => null]];",
        );
        let mut variables = BTreeMap::new();
        variables.insert("id".to_owned(), Literal::String("{user}".into()));
        let scope = Scope {
            names: &names,
            variables: &variables,
            directory: "routes",
        };
        let Some(Literal::Array(items)) = scope.literal(&expr) else {
            panic!("not an array");
        };
        let values: Vec<String> = items.iter().map(|(_, value)| value.display()).collect();
        assert_eq!(
            values,
            [
                "'/users/{user}'",
                "'routes/../routes/auth.php'",
                "'App\\\\Models\\\\User'",
                "'App\\\\Models\\\\Team'",
                "'Foo'",
                "'App\\\\Http\\\\Bar'",
                "-5",
                "['a' => true, 'b' => null]"
            ]
        );
        assert!(names.is("R", "Illuminate\\Support\\Facades\\Route"));
        assert!(Names::default().is("Route", "Illuminate\\Support\\Facades\\Route"));
        assert!(!names.is("User", "Illuminate\\Support\\Facades\\Route"));
        assert_eq!(normalize("routes/../routes/auth.php").as_deref(), Some("routes/auth.php"));
        assert_eq!(normalize("../x"), None);
    }

    #[test]
    fn calls_and_unknown_variables_have_no_literal_value() {
        let (names, expr) = first("<?php [config('app.url'), \"x$unknown\", \"{$user->id}\"];");
        let variables = BTreeMap::new();
        let scope = Scope {
            names: &names,
            variables: &variables,
            directory: "",
        };
        let crate::syntax::ExprKind::Array(items) = &expr.kind else {
            panic!()
        };
        assert!(items.iter().all(|item| scope.literal(&item.value).is_none()));
    }
}
