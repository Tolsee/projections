//! Route files evaluated as Laravel's router evaluates them: the `Route` facade's verbs, groups and resources, with
//! the attributes chained before them and the modifiers chained after, closures and included files run in their
//! group, conditions recorded as written, and loops over literal lists expanded. What needs the running application
//! is listed as unresolved, never guessed.

use crate::middleware::Middlewares;
use crate::resources::{self, Names as ResourceNames, Resource};
use crate::route::{Action, Group, Route, Unresolved, join_paths};
use projections_extractor_php_support::{
    Chain, Expr, ExprKind, Function, Link, Literal, Macro, MacroCall, Macros, Member, Names, Root, Scope, Stmt, StmtKind, bind, chain,
    normalize, parse,
};
use std::collections::BTreeMap;

mod chain;
mod groups;
mod macros;
mod modifiers;
mod resource_modifiers;
mod routes;
mod statements;

const ROUTE: &str = "Illuminate\\Support\\Facades\\Route";
/// Facades a provider calls that declare no routes.
const NOT_ROUTES: [&str; 9] = ["parent", "RateLimiter", "Gate", "View", "Blade", "Vite", "Event", "URL", "Model"];
/// How deeply included files and called methods may nest before the reader stops following them.
const MAX_DEPTH: usize = 12;
/// The longest a declaration is quoted, in characters.
const QUOTE_LENGTH: usize = 300;
/// `Route::redirect`'s default status, and `permanentRedirect`'s.
const REDIRECT_STATUS: &str = "302";
const PERMANENT_REDIRECT_STATUS: &str = "301";
/// `whereUuid`'s and `whereUlid`'s patterns, as Laravel's `RouteRegexConstraints` writes them.
const UUID_PATTERN: &str = "[\\da-fA-F]{8}-[\\da-fA-F]{4}-[\\da-fA-F]{4}-[\\da-fA-F]{4}-[\\da-fA-F]{12}";
const ULID_PATTERN: &str = "[0-7][0-9a-hjkmnp-tv-zA-HJKMNP-TV-Z]{25}";

/// What a file is read in: its names, the variables bound to literals, and, in a class, its properties and methods.
pub struct Env<'s> {
    pub path: &'s str,
    pub source: &'s str,
    pub names: &'s Names,
    pub variables: BTreeMap<String, Literal>,
    pub properties: BTreeMap<String, Literal>,
    pub methods: BTreeMap<String, &'s Function>,
}

impl Env<'_> {
    /// An expression's source, its whitespace collapsed, cut short when long.
    pub fn text(&self, expr: &Expr) -> String {
        quote(self.source.get(expr.span.clone()).unwrap_or_default())
    }
}

fn quote(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > QUOTE_LENGTH {
        collapsed.chars().take(QUOTE_LENGTH - 1).chain(['…']).collect()
    } else {
        collapsed
    }
}

/// The routes, middleware and unresolved declarations read from an application.
#[derive(Default)]
pub struct Read {
    pub routes: Vec<Route>,
    pub unresolved: Vec<Unresolved>,
    pub middleware: Middlewares,
    /// Each route file read, and whether the application's registration reached it.
    pub files: Vec<(String, bool)>,
}

pub struct Router<'r> {
    /// The application's directory: `""` or ending in `/`.
    pub root: String,
    read: &'r dyn Fn(&str) -> Option<String>,
    /// The team's `Route::macro`s: a `Route::` method Laravel doesn't have expands to what its macro does.
    macros: &'r Macros,
    pub out: Read,
    /// The files being read, innermost last.
    stack: Vec<String>,
    /// Whether a `return` was reached unconditionally in the body being run, which ends it.
    returned: bool,
    /// `Route::pattern()`'s global parameter patterns.
    patterns: BTreeMap<String, String>,
    depth: usize,
}

impl<'r> Router<'r> {
    pub fn new(root: &str, read: &'r dyn Fn(&str) -> Option<String>, macros: &'r Macros) -> Self {
        Router {
            root: root.to_owned(),
            read,
            macros,
            out: Read::default(),
            stack: Vec::new(),
            returned: false,
            patterns: BTreeMap::new(),
            depth: 0,
        }
    }

    pub fn source(&self, path: &str) -> Option<String> {
        (self.read)(path)
    }

    /// Whether a route file has been read.
    pub fn visited(&self, path: &str) -> bool {
        self.out.files.iter().any(|(file, _)| file == path)
    }

    /// The literal value of `expr`: a literal, `$this->property`, or a path `base_path()`, `app_path()` or
    /// `__DIR__` builds, as a repository-relative path.
    pub fn literal(&self, env: &Env, expr: &Expr) -> Option<Literal> {
        match &expr.kind {
            ExprKind::Property { receiver, name, .. } if matches!(&receiver.kind, ExprKind::Variable(v) if v == "this") => {
                env.properties.get(name).cloned()
            }
            ExprKind::Call {
                callee: projections_extractor_php_support::Callee::Function(function),
                args,
            } if matches!(function.as_str(), "base_path" | "app_path" | "database_path") => {
                let relative = match args.first() {
                    Some(arg) => self.literal(env, &arg.value)?.to_text()?,
                    None => String::new(),
                };
                let base = match function.as_str() {
                    "app_path" => format!("{}app", self.root),
                    "database_path" => format!("{}database", self.root),
                    _ => self.root.trim_end_matches('/').to_owned(),
                };
                Some(Literal::String(join_paths(&base, &relative)))
            }
            ExprKind::Binary { op, left, right } if op == "." => {
                let left = self.literal(env, left)?.to_text()?;
                let right = self.literal(env, right)?.to_text()?;
                Some(Literal::String(left + &right))
            }
            _ => {
                let scope = Scope {
                    names: env.names,
                    variables: &env.variables,
                    directory: env.path.rsplit_once('/').map_or("", |(directory, _)| directory),
                };
                scope.literal(expr)
            }
        }
    }

    pub fn string(&self, env: &Env, expr: Option<&Expr>) -> Option<String> {
        self.literal(env, expr?)?.to_text()
    }

    /// The strings of every argument: `middleware('auth', 'verified')` or `middleware(['auth', 'verified'])`.
    pub fn strings(&self, env: &Env, link: &Link) -> Option<Vec<String>> {
        let mut all = Vec::new();
        for arg in link.args {
            if arg.spread {
                return None;
            }
            all.extend(self.literal(env, &arg.value)?.strings()?);
        }
        Some(all)
    }

    pub fn unresolved(&mut self, env: &Env, expr: &Expr, reason: &str, group: &Group) {
        self.out.unresolved.push(Unresolved {
            text: env.text(expr),
            reason: reason.to_owned(),
            conditions: group.conditions.clone(),
            source: env.path.to_owned(),
            line: expr.line,
        });
    }

    fn unresolved_statement(&mut self, env: &Env, statement: &Stmt, reason: &str, group: &Group) {
        let text = env.source.get(statement.span.clone()).unwrap_or_default();
        self.out.unresolved.push(Unresolved {
            text: quote(text.lines().next().unwrap_or_default()),
            reason: reason.to_owned(),
            conditions: group.conditions.clone(),
            source: env.path.to_owned(),
            line: statement.line,
        });
    }

    /// Reads the route file at `path` (repository-relative) in `group`. `registered` when the application's routing
    /// registration (or a file it reads) includes it.
    pub fn file(&mut self, path: &str, group: &Group, registered: bool, from: Option<(&Env, &Expr)>) {
        let Some(path) = normalize(path) else {
            if let Some((env, expr)) = from {
                self.unresolved(env, expr, "the file is outside the repository", group);
            }
            return;
        };
        let fail = |router: &mut Self, reason: &str| match from {
            Some((env, expr)) => router.unresolved(env, expr, reason, group),
            None => router.out.unresolved.push(Unresolved {
                text: path.clone(),
                reason: reason.to_owned(),
                conditions: group.conditions.clone(),
                source: path.clone(),
                line: 1,
            }),
        };
        if self.stack.contains(&path) || self.depth >= MAX_DEPTH {
            return fail(self, "the file includes itself");
        }
        let Some(source) = self.source(&path) else {
            return fail(self, &format!("{path} isn't in the repository"));
        };
        let statements = match parse(&source, &path) {
            Ok(statements) => statements,
            Err(error) => return fail(self, &format!("PHP Projections can't read: {error}")),
        };
        if !self.visited(&path) {
            self.out.files.push((path.clone(), registered));
        }
        let names = Names::of(&statements);
        let mut env = Env {
            path: &path,
            source: &source,
            names: &names,
            variables: BTreeMap::new(),
            properties: BTreeMap::new(),
            methods: BTreeMap::new(),
        };
        self.stack.push(path.clone());
        self.depth += 1;
        self.body(&mut env, &statements, group);
        self.depth -= 1;
        self.stack.pop();
    }

    /// Runs a class's method by name, if it has one that takes nothing.
    pub fn method(&mut self, env: &mut Env, name: &str, group: &Group) -> bool {
        let Some(function) = env.methods.get(&name.to_ascii_lowercase()).copied() else {
            return false;
        };
        if self.depth >= MAX_DEPTH || !function.params.is_empty() {
            return false;
        }
        self.depth += 1;
        self.body(env, &function.body, group);
        self.depth -= 1;
        true
    }

    /// The application's global patterns, applied to the parameters of routes that don't constrain them.
    pub fn finish(mut self) -> Read {
        for route in &mut self.out.routes {
            for parameter in route.parameters() {
                if let Some(pattern) = self.patterns.get(&parameter) {
                    route.wheres.entry(parameter).or_insert_with(|| pattern.clone());
                }
            }
        }
        self.out
    }
}

/// A resource's `names`: one base name, or a name per action.
fn names_of(names: &Literal) -> ResourceNames {
    match names {
        Literal::Array(items) => ResourceNames::Each(
            items
                .iter()
                .filter_map(|(key, value)| Some((key.as_ref()?.to_text()?, value.to_text()?)))
                .collect(),
        ),
        other => other.to_text().map_or(ResourceNames::Default, ResourceNames::Base),
    }
}

/// A class's properties with literal defaults, and its methods by lowercase name.
pub type Members<'s> = (BTreeMap<String, Literal>, BTreeMap<String, &'s Function>);

/// The class a provider or bootstrap file declares, its properties with literal defaults and its methods.
pub fn class_members<'s>(statements: &'s [Stmt], router: &Router, env: &Env) -> Option<Members<'s>> {
    let class = statements.iter().find_map(|s| match &s.kind {
        StmtKind::Class(class) => Some(class),
        StmtKind::Namespace { body: Some(body), .. } => body.iter().find_map(|s| match &s.kind {
            StmtKind::Class(class) => Some(class),
            _ => None,
        }),
        _ => None,
    })?;
    let (mut properties, mut methods) = (BTreeMap::new(), BTreeMap::new());
    for member in &class.members {
        match member {
            Member::Property {
                name,
                default: Some(default),
                ..
            } => {
                if let Some(value) = router.literal(env, default) {
                    properties.insert(name.clone(), value);
                }
            }
            Member::Method { function, .. } => {
                if let Some(name) = &function.name {
                    methods.insert(name.to_ascii_lowercase(), function);
                }
            }
            _ => {}
        }
    }
    Some((properties, methods))
}
