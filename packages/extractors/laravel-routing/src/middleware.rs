//! The middleware an application configures, kept visible so a change to it shows: Laravel 11's
//! `withMiddleware(function (Middleware $middleware) { ... })` in `bootstrap/app.php`, and the `$middleware`,
//! `$middlewareGroups` and `$middlewareAliases` of an older application's `app/Http/Kernel.php`.

use crate::route::{Group, Middleware};
use crate::router::{Env, Router};
use projections_extractor_php_support::{ExprKind, Function, Literal, Root, StmtKind, chain};
use std::collections::BTreeMap;

/// Middleware by role and name, each with its entries in declaration order.
#[derive(Debug, Default)]
pub struct Middlewares(pub Vec<Middleware>);

impl Middlewares {
    /// Adds `entries` to the middleware `role` `name`, declared at `source:line` if it's new.
    pub fn add(&mut self, role: &'static str, name: &str, entries: Vec<String>, source: &str, line: usize) {
        match self.0.iter_mut().find(|m| m.role == role && m.name == name) {
            Some(existing) => existing.entries.extend(entries),
            None => self.0.push(Middleware {
                role,
                name: name.to_owned(),
                entries,
                source: source.to_owned(),
                line,
            }),
        }
    }
}

/// The strings of a literal: a class, an alias with parameters (`throttle:api`), or a list of them.
fn strings(literal: Option<Literal>) -> Option<Vec<String>> {
    literal?.strings()
}

/// Laravel 11's `withMiddleware` callback: `$middleware->web(append: [...])`, `->alias([...])`, `->append(...)`.
pub fn configure(router: &mut Router, env: &mut Env, function: &Function) {
    let Some(variable) = function.params.first().map(|p| p.name.clone()) else {
        return;
    };
    let group = Group::default();
    for statement in &function.body {
        let StmtKind::Expr(expr) = &statement.kind else { continue };
        let Some(calls) = chain(expr) else {
            router.unresolved(env, expr, "not a middleware configuration", &group);
            continue;
        };
        if !matches!(calls.root, Root::Variable(v) if v == variable) {
            router.unresolved(env, expr, "not a middleware configuration", &group);
            continue;
        }
        for link in &calls.links {
            let method = link.name.to_ascii_lowercase();
            let positional: Vec<Option<Literal>> = link
                .args
                .iter()
                .filter(|a| a.name.is_none())
                .map(|a| router.literal(env, &a.value))
                .collect();
            let named = |name: &str| link.args.iter().find(|a| a.name.as_deref() == Some(name)).map(|a| &a.value);
            let line = link.expr.line;
            match method.as_str() {
                "web" | "api" => {
                    let mut entries = Vec::new();
                    for (index, change) in ["append", "prepend", "remove", "replace"].iter().enumerate() {
                        let value = named(change).or_else(|| link.args.get(index).filter(|a| a.name.is_none()).map(|a| &a.value));
                        let Some(value) = value else { continue };
                        match router.literal(env, value) {
                            Some(Literal::Array(items)) if *change == "replace" => {
                                for (from, to) in items {
                                    let from = from.and_then(|f| f.to_text()).unwrap_or_default();
                                    entries.push(format!("replace {from} with {}", to.to_text().unwrap_or_default()));
                                }
                            }
                            Some(literal) => {
                                for item in literal.strings().unwrap_or_default() {
                                    entries.push(format!("{change} {item}"));
                                }
                            }
                            None => router.unresolved(env, link.expr, "the middleware is computed", &group),
                        }
                    }
                    router.out.middleware.add("group", &method, entries, env.path, line);
                }
                "group" | "appendtogroup" | "prependtogroup" | "removefromgroup" => {
                    let name = positional.first().cloned().flatten().and_then(|n| n.to_text());
                    let values = strings(positional.get(1).cloned().flatten());
                    let (Some(name), Some(values)) = (name, values) else {
                        router.unresolved(env, link.expr, "the middleware group is computed", &group);
                        continue;
                    };
                    let verb = match method.as_str() {
                        "group" => "",
                        "appendtogroup" => "append ",
                        "prependtogroup" => "prepend ",
                        _ => "remove ",
                    };
                    let entries = values.iter().map(|v| format!("{verb}{v}")).collect();
                    router.out.middleware.add("group", &name, entries, env.path, line);
                }
                "alias" => match positional.first().cloned().flatten() {
                    Some(Literal::Array(items)) => {
                        for (alias, class) in items {
                            if let (Some(alias), Some(class)) = (alias.and_then(|a| a.to_text()), class.to_text()) {
                                router.out.middleware.add("alias", &alias, vec![class], env.path, line);
                            }
                        }
                    }
                    _ => router.unresolved(env, link.expr, "the aliases are computed", &group),
                },
                "append" | "prepend" | "remove" | "use" => match strings(positional.first().cloned().flatten()) {
                    Some(values) => {
                        let entries = values.iter().map(|v| format!("{method} {v}")).collect();
                        router.out.middleware.add("global", "global", entries, env.path, line);
                    }
                    None => router.unresolved(env, link.expr, "the middleware is computed", &group),
                },
                // Settings of the default middleware (`validateCsrfTokens(except: [...])`, `statefulApi()`,
                // `trustProxies(at: '*')`): recorded as written.
                _ => {
                    let arguments: Vec<String> = link
                        .args
                        .iter()
                        .map(|arg| {
                            let value = env.text(&arg.value);
                            match &arg.name {
                                Some(name) => format!("{name}: {value}"),
                                None => value,
                            }
                        })
                        .collect();
                    router
                        .out
                        .middleware
                        .add("setting", link.name, vec![arguments.join(", ")], env.path, line);
                }
            }
        }
    }
}

/// An `app/Http/Kernel.php`'s middleware properties.
pub fn kernel(router: &mut Router, env: &Env, properties: &BTreeMap<String, Literal>, lines: &BTreeMap<String, usize>) {
    let line = |name: &str| lines.get(name).copied().unwrap_or(1);
    if let Some(global) = properties.get("middleware").and_then(Literal::strings) {
        router.out.middleware.add("global", "global", global, env.path, line("middleware"));
    }
    if let Some(Literal::Array(groups)) = properties.get("middlewareGroups") {
        for (name, members) in groups {
            if let (Some(name), Some(members)) = (name.as_ref().and_then(Literal::to_text), members.strings()) {
                router
                    .out
                    .middleware
                    .add("group", &name, members, env.path, line("middlewareGroups"));
            }
        }
    }
    for property in ["middlewareAliases", "routeMiddleware"] {
        if let Some(Literal::Array(aliases)) = properties.get(property) {
            for (alias, class) in aliases {
                if let (Some(alias), Some(class)) = (alias.as_ref().and_then(Literal::to_text), class.to_text()) {
                    router.out.middleware.add("alias", &alias, vec![class], env.path, line(property));
                }
            }
        }
    }
    if let Some(priority) = properties.get("middlewarePriority").and_then(Literal::strings) {
        router
            .out
            .middleware
            .add("setting", "priority", priority, env.path, line("middlewarePriority"));
    }
}

/// Whether `expr` is a closure, and its function.
pub fn closure(expr: &projections_extractor_php_support::Expr) -> Option<&Function> {
    match &expr.kind {
        ExprKind::Closure(function) => Some(function),
        _ => None,
    }
}
