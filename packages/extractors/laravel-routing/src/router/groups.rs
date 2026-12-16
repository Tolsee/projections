//! Groups: a closure or file run in the group's attributes, `Route::group()`'s array, and controllers qualified by a group's namespace.

use super::*;

impl Router<'_> {
    /// `->group(...)`: a closure run, or a file read, in the group's attributes; `Route::group([...], ...)` takes them
    /// as an array first.
    pub(super) fn group(&mut self, env: &mut Env, link: &Link, attributes: &Group, expr: &Expr, group: &Group) {
        let mut attributes = attributes.clone();
        let callback = match link.args {
            [options, callback] => {
                match self.literal(env, &options.value) {
                    Some(options @ Literal::Array(_)) => self.group_options(&options, &mut attributes),
                    _ => return self.unresolved(env, expr, "the group's attributes are computed", group),
                }
                &callback.value
            }
            [callback] => &callback.value,
            _ => return self.unresolved(env, expr, "the group's arguments are spread", group),
        };
        let under = group.merge(&attributes);
        match &callback.kind {
            ExprKind::Closure(function) => {
                let saved = env.variables.clone();
                self.body(env, &function.body, &under);
                env.variables = saved;
            }
            _ => match self.string(env, Some(callback)) {
                Some(path) => self.file(&path, &under, true, Some((env, expr))),
                None => self.unresolved(env, expr, "the group's routes are computed", group),
            },
        }
    }

    /// `Route::group()`'s array of attributes.
    pub(super) fn group_options(&self, options: &Literal, attributes: &mut Group) {
        let text = |key: &str| options.get(key).and_then(Literal::to_text);
        if let Some(prefix) = text("prefix") {
            attributes.prefix = join_paths(&attributes.prefix, &prefix);
        }
        if let Some(name) = text("as") {
            attributes.name.push_str(&name);
        }
        if let Some(middleware) = options.get("middleware").and_then(Literal::strings) {
            attributes.middleware.extend(middleware);
        }
        if let Some(middleware) = options.get("excluded_middleware").and_then(Literal::strings) {
            attributes.without_middleware.extend(middleware);
        }
        if let Some(namespace) = text("namespace") {
            attributes.namespace = Some(namespace);
        }
        if let Some(domain) = text("domain") {
            attributes.domain = Some(domain);
        }
        if let Some(controller) = text("controller") {
            attributes.controller = Some(controller);
        }
        if let Some(Literal::Array(wheres)) = options.get("where") {
            for (key, value) in wheres {
                if let (Some(key), Some(value)) = (key.as_ref().and_then(Literal::to_text), value.to_text()) {
                    attributes.wheres.insert(key, value);
                }
            }
        }
    }

    /// A controller class named in a group with a namespace: `Admin\UserController` in `App\Http\Controllers`.
    pub(super) fn qualify(&self, class: &str, group: &Group) -> String {
        match (&group.namespace, class.strip_prefix('\\')) {
            (_, Some(absolute)) => absolute.to_owned(),
            (Some(namespace), None) if !class.starts_with(namespace.as_str()) => format!("{namespace}\\{class}"),
            _ => class.to_owned(),
        }
    }
}
