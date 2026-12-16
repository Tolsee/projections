//! The modifiers chained after a route.

use super::*;

impl Router<'_> {
    /// The modifiers chained after a route: `->name()`, `->middleware()`, `->where()`, ...
    pub(super) fn modify_route(&mut self, env: &Env, route: &mut Route, links: &[Link], group: &Group) {
        for link in links {
            let method = link.name.to_ascii_lowercase();
            let first = link.args.first().map(|a| &a.value);
            let second = link.args.get(1).map(|a| &a.value);
            let pattern = match method.as_str() {
                "wherenumber" => Some("[0-9]+".to_owned()),
                "wherealpha" => Some("[a-zA-Z]+".to_owned()),
                "wherealphanumeric" => Some("[a-zA-Z0-9]+".to_owned()),
                "whereuuid" => Some(UUID_PATTERN.to_owned()),
                "whereulid" => Some(ULID_PATTERN.to_owned()),
                "wherein" => second
                    .and_then(|values| self.literal(env, values))
                    .and_then(|values| values.strings())
                    .map(|values| values.join("|")),
                _ => None,
            };
            if method.starts_with("where") && method != "where" {
                match (self.parameters(env, first), pattern) {
                    (Some(parameters), Some(pattern)) => {
                        for parameter in parameters {
                            route.wheres.insert(parameter, pattern.clone());
                        }
                    }
                    _ => self.unresolved(env, link.expr, "the constraint is computed", group),
                }
                continue;
            }
            match method.as_str() {
                "name" | "as" => match self.string(env, first) {
                    Some(name) => route.add_name(&name),
                    None => self.unresolved(env, link.expr, "the route name is computed", group),
                },
                "middleware" => match self.strings(env, link) {
                    Some(middleware) => route.middleware.extend(middleware),
                    None => self.unresolved(env, link.expr, "the middleware is computed", group),
                },
                "withoutmiddleware" => match self.strings(env, link) {
                    Some(middleware) => route.without_middleware.extend(middleware),
                    None => self.unresolved(env, link.expr, "the middleware is computed", group),
                },
                "where" => match first.and_then(|f| self.literal(env, f)) {
                    Some(Literal::Array(items)) => {
                        for (key, value) in items {
                            if let (Some(key), Some(value)) = (key.and_then(|k| k.to_text()), value.to_text()) {
                                route.wheres.insert(key, value);
                            }
                        }
                    }
                    Some(name) => match (name.to_text(), self.string(env, second)) {
                        (Some(name), Some(pattern)) => {
                            route.wheres.insert(name, pattern);
                        }
                        _ => self.unresolved(env, link.expr, "the constraint is computed", group),
                    },
                    None => self.unresolved(env, link.expr, "the constraint is computed", group),
                },
                "domain" => match self.string(env, first) {
                    Some(domain) => route.domain = Some(domain),
                    None => self.unresolved(env, link.expr, "the domain is computed", group),
                },
                "prefix" => match self.string(env, first) {
                    Some(prefix) => route.path = format!("/{}", join_paths(&prefix, &route.path)),
                    None => self.unresolved(env, link.expr, "the prefix is computed", group),
                },
                // `->can('update', 'post')` is the `can:update,post` middleware.
                "can" => {
                    let ability = self.string(env, first);
                    let models = match second {
                        Some(models) => self.literal(env, models).and_then(|m| m.strings()),
                        None => Some(Vec::new()),
                    };
                    match (ability, models) {
                        (Some(ability), Some(models)) => {
                            let mut parts = vec![ability];
                            parts.extend(models);
                            route.middleware.push(format!("can:{}", parts.join(",")));
                        }
                        _ => self.unresolved(env, link.expr, "the ability is computed", group),
                    }
                }
                "defaults" => {
                    let value = second.and_then(|v| self.literal(env, v)).map(|v| v.display());
                    match (self.string(env, first), value) {
                        (Some(key), Some(value)) => route.options.push(format!("defaults({key}, {value})")),
                        _ => self.unresolved(env, link.expr, "the default is computed", group),
                    }
                }
                "scopebindings" | "withoutscopedbindings" | "withtrashed" | "block" | "fallback" | "missing" | "lock" => {
                    let option = match method.as_str() {
                        "scopebindings" => "scopeBindings",
                        "withoutscopedbindings" => "withoutScopedBindings",
                        "withtrashed" => "withTrashed",
                        other => other,
                    };
                    if !route.options.iter().any(|o| o == option) {
                        route.options.push(option.to_owned());
                    }
                }
                _ => self.unresolved(env, link.expr, "a route modifier Projections doesn't apply", group),
            }
        }
    }
}
