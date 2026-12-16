//! Routes and the group attributes they are declared under, merged as Laravel's `RouteGroup::merge` merges them.

use std::collections::BTreeMap;

/// The attributes a group gives the routes in it: `Route::prefix('admin')->name('admin.')->middleware('auth')`, or
/// `Route::group(['prefix' => 'admin', ...])`.
#[derive(Clone, Debug, Default)]
pub struct Group {
    /// Without leading or trailing slashes.
    pub prefix: String,
    /// The name prefix (`as`), joined to each route's name as written: `admin.` and `users.index`.
    pub name: String,
    pub middleware: Vec<String>,
    pub without_middleware: Vec<String>,
    pub controller: Option<String>,
    pub namespace: Option<String>,
    pub domain: Option<String>,
    pub wheres: BTreeMap<String, String>,
    pub scope_bindings: Option<bool>,
    /// The conditions it is declared under, as written: `if (app()->isLocal())`.
    pub conditions: Vec<String>,
}

/// `old` and `new` joined with one slash, without leading or trailing ones.
pub fn join_paths(old: &str, new: &str) -> String {
    let (old, new) = (old.trim_matches('/'), new.trim_matches('/'));
    match (old.is_empty(), new.is_empty()) {
        (true, _) => new.to_owned(),
        (_, true) => old.to_owned(),
        _ => format!("{old}/{new}"),
    }
}

impl Group {
    /// `self` with `new`'s attributes nested inside it.
    pub fn merge(&self, new: &Group) -> Group {
        let namespace = match (&self.namespace, &new.namespace) {
            (_, Some(new)) if new.starts_with('\\') => Some(new.trim_start_matches('\\').to_owned()),
            (Some(old), Some(new)) => Some(format!("{}\\{}", old.trim_end_matches('\\'), new.trim_matches('\\'))),
            (None, Some(new)) => Some(new.clone()),
            (old, None) => old.clone(),
        };
        let mut wheres = self.wheres.clone();
        wheres.extend(new.wheres.clone());
        Group {
            prefix: join_paths(&self.prefix, &new.prefix),
            name: format!("{}{}", self.name, new.name),
            middleware: self.middleware.iter().chain(&new.middleware).cloned().collect(),
            without_middleware: self.without_middleware.iter().chain(&new.without_middleware).cloned().collect(),
            controller: new.controller.clone().or_else(|| self.controller.clone()),
            namespace,
            domain: new.domain.clone().or_else(|| self.domain.clone()),
            wheres,
            scope_bindings: new.scope_bindings.or(self.scope_bindings),
            conditions: self.conditions.iter().chain(&new.conditions).cloned().collect(),
        }
    }
}

/// What a route runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A controller's method, or its `__invoke` when `method` is `None`.
    Controller {
        class: String,
        method: Option<String>,
    },
    Closure,
    /// `Route::view`: the view it renders.
    View(String),
    /// `Route::redirect`: where to and with what status.
    Redirect {
        to: String,
        status: String,
    },
    /// The health check `withRouting(health:)` adds.
    Health,
    /// An action the reader can't name, as written.
    Unknown(String),
}

impl Action {
    /// As `route:list` shows it: `App\Http\Controllers\TicketController@show`, `Closure`.
    pub fn shown(&self) -> String {
        match self {
            Action::Controller {
                class,
                method: Some(method),
            } => format!("{class}@{method}"),
            Action::Controller { class, method: None } => class.clone(),
            Action::Closure => "Closure".into(),
            Action::View(view) => format!("view {view}"),
            Action::Redirect { to, status } => format!("redirect {to} {status}"),
            Action::Health => "health check".into(),
            Action::Unknown(text) => text.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Route {
    /// `GET` and `HEAD`, `POST`, ..., or `ANY`.
    pub verbs: Vec<String>,
    /// With a leading slash: `/tickets/{ticket}`.
    pub path: String,
    pub action: Action,
    pub name: Option<String>,
    pub middleware: Vec<String>,
    pub without_middleware: Vec<String>,
    pub wheres: BTreeMap<String, String>,
    pub domain: Option<String>,
    /// Its other settings, as written: `defaults('status', 302)`, `withTrashed`, `scopeBindings`, `fallback`.
    pub options: Vec<String>,
    pub conditions: Vec<String>,
    pub source: String,
    pub line: usize,
}

impl Route {
    /// A route at `uri` under `group`.
    pub fn new(verbs: Vec<String>, uri: &str, action: Action, group: &Group, source: &str, line: usize) -> Route {
        let joined = join_paths(&group.prefix, uri);
        let mut options = Vec::new();
        if let Some(scoped) = group.scope_bindings {
            options.push(if scoped { "scopeBindings" } else { "withoutScopedBindings" }.to_owned());
        }
        Route {
            verbs,
            path: format!("/{joined}"),
            action,
            // `RouteGroup::merge` puts the group's `as` in the route's action, which `getName()` returns: a route without
            // a name of its own in `Route::name('admin.')` is named `admin.`, as `route:list` shows it.
            name: (!group.name.is_empty()).then(|| group.name.clone()),
            middleware: group.middleware.clone(),
            without_middleware: group.without_middleware.clone(),
            wheres: group.wheres.clone(),
            domain: group.domain.clone(),
            options,
            conditions: group.conditions.clone(),
            source: source.to_owned(),
            line,
        }
    }

    /// Appends to its name, as `->name()` does.
    pub fn add_name(&mut self, name: &str) {
        self.name = Some(format!("{}{name}", self.name.clone().unwrap_or_default()));
    }

    /// The parameters its path declares, without `?` or a binding field: `ticket` for `{ticket:slug?}`.
    pub fn parameters(&self) -> Vec<String> {
        let mut parameters = Vec::new();
        let mut rest = self.path.as_str();
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}') else { break };
            let inner = &rest[start + 1..start + end];
            let name = inner.trim_end_matches('?').split(':').next().unwrap_or_default();
            parameters.push(name.to_owned());
            rest = &rest[start + end + 1..];
        }
        parameters
    }
}

/// A declaration the reader can't expand without running the application.
#[derive(Clone, Debug)]
pub struct Unresolved {
    pub text: String,
    pub reason: String,
    pub conditions: Vec<String>,
    pub source: String,
    pub line: usize,
}

/// A middleware stack or setting the application configures: the global stack, a group, an alias or another setting.
#[derive(Clone, Debug)]
pub struct Middleware {
    /// `global`, `group`, `alias` or `setting`.
    pub role: &'static str,
    pub name: String,
    /// Its middleware, or its changes (`append App\Http\Middleware\HandleInertiaRequests`), as declared.
    pub entries: Vec<String>,
    pub source: String,
    pub line: usize,
}

#[cfg(test)]
mod tests {
    use super::{Action, Group, Route, join_paths};

    #[test]
    fn groups_nest_as_laravel_merges_them() {
        assert_eq!(join_paths("/admin/", "/users"), "admin/users");
        assert_eq!(join_paths("", "/"), "");
        let outer = Group {
            prefix: "admin".into(),
            name: "admin.".into(),
            middleware: vec!["web".into()],
            namespace: Some("App\\Http\\Controllers".into()),
            ..Group::default()
        };
        let inner = Group {
            prefix: "users".into(),
            name: "users.".into(),
            middleware: vec!["auth".into()],
            namespace: Some("Admin".into()),
            ..Group::default()
        };
        let merged = outer.merge(&inner);
        assert_eq!(merged.prefix, "admin/users");
        assert_eq!(merged.name, "admin.users.");
        assert_eq!(merged.middleware, ["web", "auth"]);
        assert_eq!(merged.namespace.as_deref(), Some("App\\Http\\Controllers\\Admin"));
        // A route's name is the group's prefix and its own, or the prefix alone when it names none.
        let mut named = Route::new(vec!["GET".into()], "/users", Action::Closure, &merged, "routes/web.php", 1);
        let unnamed = named.clone();
        named.add_name("index");
        assert_eq!(named.name.as_deref(), Some("admin.users.index"));
        assert_eq!(unnamed.name.as_deref(), Some("admin.users."));
        assert_eq!(unnamed.path, "/admin/users/users");
    }
}
