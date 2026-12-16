//! A resource's options array and the modifiers chained after it.

use super::*;

impl Router<'_> {
    /// A resource's options array: `['only' => [...], 'names' => [...], 'parameters' => [...]]`.
    pub(super) fn resource_options(&mut self, env: &Env, resource: &mut Resource, options: &Expr, expr: &Expr, group: &Group) {
        let Some(options) = self.literal(env, options) else {
            return self.unresolved(env, expr, "the resource's options are computed", group);
        };
        if let Some(only) = options.get("only").and_then(Literal::strings) {
            resource.only = Some(only);
        }
        if let Some(except) = options.get("except").and_then(Literal::strings) {
            resource.except = except;
        }
        if let Some(names) = options.get("names") {
            resource.names = names_of(names);
        }
        if let Some(Literal::Array(parameters)) = options.get("parameters") {
            for (key, value) in parameters {
                if let (Some(key), Some(value)) = (key.as_ref().and_then(Literal::to_text), value.to_text()) {
                    resource.parameters.insert(key, value);
                }
            }
        }
        if let Some(middleware) = options.get("middleware").and_then(Literal::strings) {
            resource.middleware.extend(middleware);
        }
        if options.get("shallow") == Some(&Literal::Bool(true)) {
            resource.shallow = true;
        }
    }

    /// The modifiers chained after a resource: `->only()`, `->except()`, `->names()`, `->parameters()`, ...
    pub(super) fn modify_resource(&mut self, env: &Env, resource: &mut Resource, links: &[Link], group: &Group) {
        for link in links {
            let method = link.name.to_ascii_lowercase();
            let first = link.args.first().map(|a| &a.value);
            let second = link.args.get(1).map(|a| &a.value);
            let strings = self.strings(env, link);
            let applied = match method.as_str() {
                "only" => strings.map(|s| resource.only = Some(s)).is_some(),
                "except" => strings.map(|s| resource.except = s).is_some(),
                "middleware" => strings.map(|s| resource.middleware.extend(s)).is_some(),
                "withoutmiddleware" => strings.map(|s| resource.without_middleware.extend(s)).is_some(),
                "middlewarefor" | "withoutmiddlewarefor" => {
                    let actions = first.and_then(|f| self.literal(env, f)).and_then(|f| f.strings());
                    let middleware = second.and_then(|s| self.literal(env, s)).and_then(|s| s.strings());
                    match (actions, middleware) {
                        (Some(actions), Some(middleware)) if method == "middlewarefor" => {
                            resource.middleware_for.push((actions, middleware));
                            true
                        }
                        (Some(actions), Some(middleware)) => {
                            resource.without_middleware_for.push((actions, middleware));
                            true
                        }
                        _ => false,
                    }
                }
                "names" => first
                    .and_then(|f| self.literal(env, f))
                    .map(|n| resource.names = names_of(&n))
                    .is_some(),
                "name" => match (self.string(env, first), self.string(env, second)) {
                    (Some(action), Some(name)) => {
                        let mut names = match std::mem::take(&mut resource.names) {
                            ResourceNames::Each(names) => names,
                            _ => BTreeMap::new(),
                        };
                        names.insert(action, name);
                        resource.names = ResourceNames::Each(names);
                        true
                    }
                    _ => false,
                },
                "parameters" => match first.and_then(|f| self.literal(env, f)) {
                    Some(Literal::Array(items)) => {
                        for (key, value) in items {
                            if let (Some(key), Some(value)) = (key.and_then(|k| k.to_text()), value.to_text()) {
                                resource.parameters.insert(key, value);
                            }
                        }
                        true
                    }
                    _ => false,
                },
                "parameter" => match (self.string(env, first), self.string(env, second)) {
                    (Some(resource_name), Some(parameter)) => {
                        resource.parameters.insert(resource_name, parameter);
                        true
                    }
                    _ => false,
                },
                "scoped" => {
                    match first.map(|f| self.literal(env, f)) {
                        Some(Some(Literal::Array(items))) => {
                            for (key, value) in items {
                                if let (Some(key), Some(value)) = (key.and_then(|k| k.to_text()), value.to_text()) {
                                    resource.scoped.insert(key, value);
                                }
                            }
                        }
                        Some(_) => return self.unresolved(env, link.expr, "the scoped fields are computed", group),
                        None => {}
                    }
                    resource.options.push("scopeBindings".into());
                    true
                }
                "where" => match first.and_then(|f| self.literal(env, f)) {
                    Some(Literal::Array(items)) => {
                        for (key, value) in items {
                            if let (Some(key), Some(value)) = (key.and_then(|k| k.to_text()), value.to_text()) {
                                resource.wheres.insert(key, value);
                            }
                        }
                        true
                    }
                    _ => false,
                },
                "shallow" => {
                    resource.shallow = first.is_none_or(|f| self.literal(env, f) != Some(Literal::Bool(false)));
                    true
                }
                "creatable" => {
                    resource.creatable = true;
                    true
                }
                "destroyable" => {
                    resource.destroyable = true;
                    true
                }
                "withtrashed" | "missing" => {
                    let option = if method == "withtrashed" { "withTrashed" } else { "missing" };
                    resource.options.push(option.into());
                    true
                }
                _ => {
                    self.unresolved(env, link.expr, "a resource modifier Projections doesn't apply", group);
                    continue;
                }
            };
            if !applied {
                self.unresolved(env, link.expr, "the resource modifier's arguments are computed", group);
            }
        }
    }
}
