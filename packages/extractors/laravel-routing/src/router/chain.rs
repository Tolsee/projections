//! `Route::...` chains: the registrar's attributes, then the group, route or resource they lead to.

use super::*;

impl Router<'_> {
    /// `Route::...` chains: attributes, then a group, a route or a resource and its modifiers.
    pub(super) fn route_chain(&mut self, env: &mut Env, calls: &Chain, expr: &Expr, group: &Group) {
        let mut attributes = Group::default();
        for (index, link) in calls.links.iter().enumerate() {
            let rest = &calls.links[index + 1..];
            let method = link.name.to_ascii_lowercase();
            let first = link.args.first().map(|a| &a.value);
            match method.as_str() {
                "prefix" => match self.string(env, first) {
                    Some(prefix) => attributes.prefix = join_paths(&attributes.prefix, &prefix),
                    None => return self.unresolved(env, expr, "the prefix is computed", group),
                },
                "name" | "as" => match self.string(env, first) {
                    Some(name) => attributes.name.push_str(&name),
                    None => return self.unresolved(env, expr, "the name is computed", group),
                },
                "middleware" => match self.list(env, link, expr, group, "middleware") {
                    Some(middleware) => attributes.middleware.extend(middleware),
                    None => return,
                },
                "withoutmiddleware" => match self.list(env, link, expr, group, "middleware") {
                    Some(middleware) => attributes.without_middleware.extend(middleware),
                    None => return,
                },
                "controller" | "namespace" | "domain" => match self.string(env, first) {
                    Some(value) => {
                        let value = value.trim_start_matches('\\').to_owned();
                        match method.as_str() {
                            "controller" => attributes.controller = Some(value),
                            "namespace" => attributes.namespace = Some(value),
                            _ => attributes.domain = Some(value),
                        }
                    }
                    None => return self.unresolved(env, expr, &format!("the {method} is computed"), group),
                },
                "where" => match first.and_then(|f| self.literal(env, f)) {
                    Some(Literal::Array(items)) => {
                        for (key, value) in items {
                            if let (Some(key), Some(value)) = (key.and_then(|k| k.to_text()), value.to_text()) {
                                attributes.wheres.insert(key, value);
                            }
                        }
                    }
                    _ => return self.unresolved(env, expr, "the constraints are computed", group),
                },
                "scopebindings" => attributes.scope_bindings = Some(true),
                "withoutscopedbindings" => attributes.scope_bindings = Some(false),
                "missing" => {}
                "group" => return self.group(env, link, &attributes, expr, group),
                "get" | "post" | "put" | "patch" | "delete" | "options" | "any" | "match" | "view" | "redirect" | "permanentredirect"
                | "fallback" => {
                    let under = group.merge(&attributes);
                    match self.route(env, &method, link, &under) {
                        Ok(mut route) => {
                            self.modify_route(env, &mut route, rest, &under);
                            self.out.routes.push(route);
                        }
                        Err(reason) => self.unresolved(env, expr, &reason, group),
                    }
                    return;
                }
                "resource" | "apiresource" | "singleton" | "apisingleton" => {
                    let under = group.merge(&attributes);
                    let args = bind(link.args, &["name", "controller", "options"]).unwrap_or_default();
                    let (Some(name), Some(controller)) = (
                        self.string(env, args.first().copied().flatten()),
                        self.string(env, args.get(1).copied().flatten()),
                    ) else {
                        return self.unresolved(env, expr, "the resource or its controller is computed", group);
                    };
                    let mut resource = Resource {
                        name,
                        controller: self.qualify(&controller, &under),
                        api: method.starts_with("api"),
                        singleton: method.ends_with("singleton"),
                        ..Resource::default()
                    };
                    if let Some(options) = args.get(2).copied().flatten() {
                        self.resource_options(env, &mut resource, options, expr, group);
                    }
                    self.modify_resource(env, &mut resource, rest, &under);
                    let routes = resources::expand(&resource, &under, env.path, expr.line);
                    self.out.routes.extend(routes);
                    return;
                }
                "resources" | "apiresources" | "singletons" | "apisingletons" => {
                    let under = group.merge(&attributes);
                    let Some(Literal::Array(items)) = first.and_then(|f| self.literal(env, f)) else {
                        return self.unresolved(env, expr, "the resources are computed", group);
                    };
                    for (name, controller) in items {
                        let (Some(name), Some(controller)) = (name.and_then(|n| n.to_text()), controller.to_text()) else {
                            continue;
                        };
                        let mut resource = Resource {
                            name,
                            controller: self.qualify(&controller, &under),
                            api: method.starts_with("api"),
                            singleton: method.ends_with("singletons"),
                            ..Resource::default()
                        };
                        if let Some(options) = link.args.get(1).map(|a| &a.value) {
                            self.resource_options(env, &mut resource, options, expr, group);
                        }
                        self.out.routes.extend(resources::expand(&resource, &under, env.path, expr.line));
                    }
                    return;
                }
                "pattern" => {
                    let args = bind(link.args, &["key", "pattern"]).unwrap_or_default();
                    match (
                        self.string(env, args.first().copied().flatten()),
                        self.string(env, args.get(1).copied().flatten()),
                    ) {
                        (Some(key), Some(pattern)) => {
                            self.patterns.insert(key, pattern);
                        }
                        _ => self.unresolved(env, expr, "the pattern is computed", group),
                    }
                    return;
                }
                "patterns" => {
                    match first.and_then(|f| self.literal(env, f)) {
                        Some(Literal::Array(items)) => {
                            for (key, value) in items {
                                if let (Some(key), Some(value)) = (key.and_then(|k| k.to_text()), value.to_text()) {
                                    self.patterns.insert(key, value);
                                }
                            }
                        }
                        _ => self.unresolved(env, expr, "the patterns are computed", group),
                    }
                    return;
                }
                "middlewaregroup" | "pushmiddlewaretogroup" | "prependmiddlewaretogroup" | "aliasmiddleware" => {
                    let args = bind(link.args, &["name", "middleware"]).unwrap_or_default();
                    let name = self.string(env, args.first().copied().flatten());
                    let values = args
                        .get(1)
                        .copied()
                        .flatten()
                        .and_then(|v| self.literal(env, v))
                        .and_then(|v| v.strings());
                    let (Some(name), Some(values)) = (name, values) else {
                        return self.unresolved(env, expr, "the middleware is computed", group);
                    };
                    let (role, entries) = match method.as_str() {
                        "aliasmiddleware" => ("alias", values),
                        "middlewaregroup" => ("group", values),
                        "pushmiddlewaretogroup" => ("group", values.iter().map(|v| format!("append {v}")).collect()),
                        _ => ("group", values.iter().map(|v| format!("prepend {v}")).collect()),
                    };
                    self.out.middleware.add(role, &name, entries, env.path, expr.line);
                    return;
                }
                // Bindings and macros change how routes resolve their parameters, not the routes.
                "bind" | "model" | "macro" | "substitutebindings" | "middlewarepriority" => return,
                _ => match self.macros.get(link.name) {
                    Some(expand) if rest.is_empty() => return self.expand(env, expand, link, expr, &group.merge(&attributes)),
                    Some(_) => return self.unresolved(env, expr, "calls a method on what a macro declares", group),
                    None => return self.unresolved(env, expr, "a Route method Projections doesn't expand", group),
                },
            }
        }
    }
}
