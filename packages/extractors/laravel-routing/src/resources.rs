//! `Route::resource`, `apiResource`, `singleton` and `apiSingleton`, expanded to their actions' routes as Laravel's
//! `ResourceRegistrar` expands them.

use crate::route::{Action, Group, Route};
use projections_extractor_php_support::laravel::singular;
use std::collections::BTreeMap;

const RESOURCE: [&str; 7] = ["index", "create", "store", "show", "edit", "update", "destroy"];
const API_RESOURCE: [&str; 5] = ["index", "store", "show", "update", "destroy"];
const SINGLETON: [&str; 3] = ["show", "edit", "update"];
const CREATABLE_SINGLETON: [&str; 6] = ["create", "store", "show", "edit", "update", "destroy"];
const API_SINGLETON: [&str; 2] = ["show", "update"];
const CREATABLE_API_SINGLETON: [&str; 4] = ["store", "show", "update", "destroy"];
/// The actions a shallow nested resource routes at its own path, not under its parent's.
const MEMBER_ACTIONS: [&str; 4] = ["show", "edit", "update", "destroy"];

/// How a resource's routes are named: by its name, by another base name, or one by one.
#[derive(Clone, Debug, Default)]
pub enum Names {
    #[default]
    Default,
    Base(String),
    Each(BTreeMap<String, String>),
}

#[derive(Clone, Debug, Default)]
pub struct Resource {
    /// As written: `photos`, `photos.comments` (nested) or `admin/photos` (prefixed).
    pub name: String,
    pub controller: String,
    pub api: bool,
    pub singleton: bool,
    pub only: Option<Vec<String>>,
    pub except: Vec<String>,
    pub names: Names,
    /// Route parameters by resource name: `parameters(['photos' => 'image'])`.
    pub parameters: BTreeMap<String, String>,
    /// Binding fields by parameter: `scoped(['comment' => 'slug'])`.
    pub scoped: BTreeMap<String, String>,
    pub shallow: bool,
    pub creatable: bool,
    pub destroyable: bool,
    pub middleware: Vec<String>,
    pub without_middleware: Vec<String>,
    /// `middlewareFor(['create', 'store'], 'can:create,App\Models\Ticket')`.
    pub middleware_for: Vec<(Vec<String>, Vec<String>)>,
    /// `withoutMiddlewareFor(['index', 'show'], 'auth')`: middleware those actions' routes go without.
    pub without_middleware_for: Vec<(Vec<String>, Vec<String>)>,
    pub wheres: BTreeMap<String, String>,
    pub options: Vec<String>,
}

impl Resource {
    fn actions(&self) -> Vec<&'static str> {
        let mut actions: Vec<&'static str> = match (self.singleton, self.api, self.creatable) {
            (false, false, _) => RESOURCE.to_vec(),
            (false, true, _) => API_RESOURCE.to_vec(),
            (true, false, false) => SINGLETON.to_vec(),
            (true, false, true) => CREATABLE_SINGLETON.to_vec(),
            (true, true, false) => API_SINGLETON.to_vec(),
            (true, true, true) => CREATABLE_API_SINGLETON.to_vec(),
        };
        if self.singleton && self.destroyable && !actions.contains(&"destroy") {
            actions.push("destroy");
        }
        if let Some(only) = &self.only {
            actions.retain(|action| only.iter().any(|o| o == action));
        }
        actions.retain(|action| !self.except.iter().any(|e| e == action));
        actions
    }

    /// A resource's route parameter: its `parameters()` name, else its singular with `-` as `_`.
    fn wildcard(&self, resource: &str) -> String {
        self.parameters
            .get(resource)
            .cloned()
            .unwrap_or_else(|| singular(resource))
            .replace('-', "_")
    }

    fn name(&self, base: &str, action: &str) -> String {
        match &self.names {
            Names::Each(names) if names.contains_key(action) => names[action].clone(),
            Names::Base(base) => format!("{base}.{action}"),
            _ => format!("{base}.{action}"),
        }
    }
}

/// The verbs and the path after the resource's own of an action: `edit` is `GET`/`HEAD` at `{photo}/edit`.
fn route_of(action: &str, singleton: bool, parameter: &str) -> (Vec<&'static str>, String) {
    let member = if singleton { String::new() } else { format!("{{{parameter}}}") };
    let get = vec!["GET", "HEAD"];
    match action {
        "index" => (get, String::new()),
        "create" => (get, "create".into()),
        "store" => (vec!["POST"], String::new()),
        "show" => (get, member),
        "edit" => (get, if singleton { "edit".into() } else { format!("{member}/edit") }),
        "update" => (vec!["PUT", "PATCH"], member),
        _ => (vec!["DELETE"], member),
    }
}

/// The routes `resource` declares under `group`.
pub fn expand(resource: &Resource, group: &Group, source: &str, line: usize) -> Vec<Route> {
    let (group, name) = match resource.name.rsplit_once('/') {
        Some((prefix, name)) => (
            group.merge(&Group {
                prefix: prefix.to_owned(),
                ..Group::default()
            }),
            name.to_owned(),
        ),
        None => (group.clone(), resource.name.clone()),
    };
    let segments: Vec<&str> = name.split('.').collect();
    let (parents, last) = segments.split_at(segments.len() - 1);
    let last = last[0];
    let parent_path: Vec<String> = parents
        .iter()
        .map(|parent| format!("{parent}/{{{}}}", resource.wildcard(parent)))
        .collect();
    let nested = |own: &str| {
        let mut parts = parent_path.clone();
        parts.push(own.to_owned());
        parts.join("/")
    };
    let parameter = resource.wildcard(last);
    let mut routes = Vec::new();
    for action in resource.actions() {
        let (verbs, member) = route_of(action, resource.singleton, &parameter);
        let shallow = resource.shallow && !parents.is_empty() && MEMBER_ACTIONS.contains(&action);
        let base = if shallow { last.to_owned() } else { nested(last) };
        let mut uri = if member.is_empty() { base } else { format!("{base}/{member}") };
        for (parameter, field) in &resource.scoped {
            uri = uri.replace(&format!("{{{parameter}}}"), &format!("{{{parameter}:{field}}}"));
        }
        let action_name = if shallow { last.to_owned() } else { name.clone() };
        let mut route = Route::new(
            verbs.iter().map(|v| (*v).to_owned()).collect(),
            &uri,
            Action::Controller {
                class: resource.controller.clone(),
                method: Some(action.to_owned()),
            },
            &group,
            source,
            line,
        );
        route.add_name(&resource.name(&action_name, action));
        route.middleware.extend(resource.middleware.iter().cloned());
        for (actions, middleware) in &resource.middleware_for {
            if actions.iter().any(|a| a == action) {
                route.middleware.extend(middleware.iter().cloned());
            }
        }
        route.without_middleware.extend(resource.without_middleware.iter().cloned());
        for (actions, middleware) in &resource.without_middleware_for {
            if actions.iter().any(|a| a == action) {
                route.without_middleware.extend(middleware.iter().cloned());
            }
        }
        route.wheres.extend(resource.wheres.clone());
        route.options.extend(resource.options.iter().cloned());
        routes.push(route);
    }
    routes
}

#[cfg(test)]
mod tests {
    use super::{Resource, expand};
    use crate::route::Group;

    fn table(resource: &Resource) -> Vec<String> {
        expand(resource, &Group::default(), "routes/web.php", 1)
            .iter()
            .map(|r| format!("{} {} {}", r.verbs.join("|"), r.path, r.name.as_deref().unwrap_or("-")))
            .collect()
    }

    #[test]
    fn expands_resources_as_the_resource_registrar_does() {
        let photos = Resource {
            name: "photos".into(),
            controller: "PhotoController".into(),
            ..Resource::default()
        };
        assert_eq!(
            table(&photos),
            [
                "GET|HEAD /photos photos.index",
                "GET|HEAD /photos/create photos.create",
                "POST /photos photos.store",
                "GET|HEAD /photos/{photo} photos.show",
                "GET|HEAD /photos/{photo}/edit photos.edit",
                "PUT|PATCH /photos/{photo} photos.update",
                "DELETE /photos/{photo} photos.destroy",
            ]
        );
        let comments = Resource {
            name: "photos.comments".into(),
            controller: "CommentController".into(),
            api: true,
            shallow: true,
            only: Some(vec!["index".into(), "show".into()]),
            ..Resource::default()
        };
        assert_eq!(
            table(&comments),
            [
                "GET|HEAD /photos/{photo}/comments photos.comments.index",
                "GET|HEAD /comments/{comment} comments.show",
            ]
        );
        let profile = Resource {
            name: "admin/profile".into(),
            controller: "ProfileController".into(),
            singleton: true,
            destroyable: true,
            ..Resource::default()
        };
        assert_eq!(
            table(&profile),
            [
                "GET|HEAD /admin/profile profile.show",
                "GET|HEAD /admin/profile/edit profile.edit",
                "PUT|PATCH /admin/profile profile.update",
                "DELETE /admin/profile profile.destroy",
            ]
        );
    }
}
