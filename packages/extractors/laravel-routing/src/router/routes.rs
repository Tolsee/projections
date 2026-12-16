//! Routes: what a verb, `match`, `view`, `redirect` or `fallback` declares, and what its action runs.

use super::*;

impl Router<'_> {
    /// What a route's action argument runs.
    pub(super) fn action(&self, env: &Env, expr: Option<&Expr>, group: &Group) -> Action {
        let Some(expr) = expr else {
            return match &group.controller {
                Some(controller) => Action::Controller {
                    class: controller.clone(),
                    method: None,
                },
                None => Action::Unknown("no action".into()),
            };
        };
        if let ExprKind::Closure(_) = expr.kind {
            return Action::Closure;
        }
        let class_constant = matches!(&expr.kind, ExprKind::ClassConstant { name, .. } if name.eq_ignore_ascii_case("class"));
        match self.literal(env, expr) {
            Some(Literal::String(text)) if text.contains('@') => {
                let (class, method) = text.split_once('@').unwrap_or_default();
                Action::Controller {
                    class: self.qualify(class, group),
                    method: Some(method.to_owned()),
                }
            }
            Some(Literal::String(class)) if class_constant => Action::Controller { class, method: None },
            Some(Literal::String(method)) if group.controller.is_some() => Action::Controller {
                class: self.qualify(group.controller.as_deref().unwrap_or_default(), group),
                method: Some(method),
            },
            Some(Literal::String(class)) => Action::Controller {
                class: self.qualify(&class, group),
                method: None,
            },
            Some(array @ Literal::Array(_)) => {
                if let Some(uses) = array.get("uses").and_then(Literal::to_text) {
                    let (class, method) = uses.split_once('@').map_or((uses.as_str(), None), |(c, m)| (c, Some(m)));
                    return Action::Controller {
                        class: self.qualify(class, group),
                        method: method.map(str::to_owned),
                    };
                }
                match array.strings().as_deref() {
                    Some([class, method]) => Action::Controller {
                        class: class.trim_start_matches('\\').to_owned(),
                        method: Some(method.clone()),
                    },
                    Some([class]) => Action::Controller {
                        class: class.trim_start_matches('\\').to_owned(),
                        method: None,
                    },
                    _ => Action::Unknown(env.text(expr)),
                }
            }
            _ => Action::Unknown(env.text(expr)),
        }
    }

    /// A route declared by `method` (`get`, `match`, `view`, `redirect`, `fallback`, ...) under `group`.
    pub(super) fn route(&self, env: &Env, method: &str, link: &Link, group: &Group) -> Result<Route, String> {
        let params: &[&str] = match method {
            "match" => &["methods", "uri", "action"],
            "view" => &["uri", "view", "data", "status", "headers"],
            "redirect" | "permanentredirect" => &["uri", "destination", "status"],
            "fallback" => &["action"],
            _ => &["uri", "action"],
        };
        let args = bind(link.args, params).ok_or("its arguments are spread or misnamed")?;
        let at = |name: &str| params.iter().position(|p| *p == name).and_then(|i| args[i]);
        let uri = match method {
            "fallback" => "{fallback}".to_owned(),
            _ => self.string(env, at("uri")).ok_or("the path is computed")?,
        };
        let get = || vec!["GET".to_owned(), "HEAD".to_owned()];
        let verbs = match method {
            "match" => {
                let mut verbs: Vec<String> = at("methods")
                    .and_then(|m| self.literal(env, m))
                    .and_then(|m| m.strings())
                    .ok_or("the methods are computed")?
                    .iter()
                    .map(|v| v.to_ascii_uppercase())
                    .collect();
                if verbs.iter().any(|v| v == "GET") && !verbs.iter().any(|v| v == "HEAD") {
                    let at = verbs.iter().position(|v| v == "GET").unwrap_or(0);
                    verbs.insert(at + 1, "HEAD".into());
                }
                verbs
            }
            "get" | "view" | "fallback" => get(),
            "any" | "redirect" | "permanentredirect" => vec!["ANY".to_owned()],
            other => vec![other.to_ascii_uppercase()],
        };
        let action = match method {
            "view" => Action::View(self.string(env, at("view")).ok_or("the view is computed")?),
            "redirect" | "permanentredirect" => Action::Redirect {
                to: self.string(env, at("destination")).ok_or("the destination is computed")?,
                status: match (method, at("status")) {
                    ("permanentredirect", _) => PERMANENT_REDIRECT_STATUS.to_owned(),
                    (_, Some(status)) => self.string(env, Some(status)).ok_or("the status is computed")?,
                    (_, None) => REDIRECT_STATUS.to_owned(),
                },
            },
            _ => self.action(env, at("action"), group),
        };
        let mut route = Route::new(verbs, &uri, action, group, env.path, link.expr.line);
        // An action array may name the route and its middleware too: `['uses' => ..., 'as' => ..., 'middleware' => ...]`.
        if let Some(array @ Literal::Array(_)) = at("action").and_then(|action| self.literal(env, action)) {
            if let Some(middleware) = array.get("middleware") {
                route
                    .middleware
                    .extend(middleware.strings().ok_or("the action's middleware is computed")?);
            }
            if let Some(name) = array.get("as").and_then(Literal::to_text) {
                route.add_name(&name);
            }
        }
        if method == "fallback" {
            route.wheres.insert("fallback".into(), ".*".into());
            route.options.push("fallback".into());
        }
        Ok(route)
    }

    /// Parameter names a `where*` helper constrains: one or a list.
    pub(super) fn parameters(&self, env: &Env, expr: Option<&Expr>) -> Option<Vec<String>> {
        self.literal(env, expr?)?.strings()
    }
}
