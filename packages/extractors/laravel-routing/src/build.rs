//! The `api/v0` extraction of an application's routes: one entity per route, per middleware stack, alias or setting the
//! application configures, and per declaration it couldn't expand. A middleware group's members are recorded once, on
//! it; each route names the groups and middleware it goes through, so changing either shows.

use crate::route::{Middleware, Route, Unresolved};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// An item's ID: its kind, its application's directory, then its key. A route's key is its path, then its verbs after a
/// space, which sorts before any path character, so IDs order routes by path.
fn id(kind: &str, app: &str, key: &str) -> String {
    if app.is_empty() {
        format!("{kind}:{key}")
    } else {
        format!("{kind}:{app}:{key}")
    }
}

fn evidence(source: &str, line: usize) -> Value {
    json!([{"kind":"laravel-routes","source":source,"location":{"line":line}}])
}

/// What a route runs and what it goes through, as one line: `App\Http\Controllers\TicketController@show as
/// tickets.show middleware [web, auth] where {ticket: [0-9]+}`.
pub fn signature(route: &Route) -> String {
    let mut signature = route.action.shown();
    if let Some(name) = &route.name {
        signature.push_str(&format!(" as {name}"));
    }
    if !route.middleware.is_empty() {
        signature.push_str(&format!(" middleware [{}]", route.middleware.join(", ")));
    }
    if !route.without_middleware.is_empty() {
        signature.push_str(&format!(" withoutMiddleware [{}]", route.without_middleware.join(", ")));
    }
    if !route.wheres.is_empty() {
        let wheres: Vec<String> = route.wheres.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        signature.push_str(&format!(" where {{{}}}", wheres.join(", ")));
    }
    if let Some(domain) = &route.domain {
        signature.push_str(&format!(" domain {domain}"));
    }
    for option in &route.options {
        signature.push_str(&format!(" {option}"));
    }
    for condition in &route.conditions {
        signature.push_str(&format!(" {condition}"));
    }
    signature
}

/// The entities of the application at `app` (its directory without a trailing slash, `""` at the repository root).
pub fn entities(app: &str, routes: &[Route], middleware: &[Middleware], unresolved: &[Unresolved]) -> Vec<Value> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut unique = |identity: String| {
        let count = seen.entry(identity.clone()).or_default();
        *count += 1;
        if *count == 1 { identity } else { format!("{identity} #{count}") }
    };
    let mut entities = Vec::new();
    for item in middleware {
        let key = match item.role {
            "global" => "global".to_owned(),
            role => format!("{role}:{}", item.name),
        };
        let signature = if item.entries.is_empty() {
            "no middleware".to_owned()
        } else {
            item.entries.join(", ")
        };
        entities.push(json!({
            "id": unique(id("middleware", app, &key)), "kind": "middleware", "label": item.name,
            "confidence": "authoritative",
            "data": {"signature": signature, "role": item.role, "entries": item.entries},
            "evidence": evidence(&item.source, item.line),
        }));
    }
    for route in routes {
        let verbs = route.verbs.join("|");
        let mut key = format!("{} {verbs}", route.path);
        if let Some(domain) = &route.domain {
            key.push_str(&format!(" {domain}"));
        }
        let (controller, method) = match &route.action {
            crate::route::Action::Controller { class, method } => (Some(class.clone()), method.clone()),
            _ => (None, None),
        };
        let uri = route.path.trim_start_matches('/');
        entities.push(json!({
            "id": unique(id("route", app, &key)), "kind": "route", "label": format!("{verbs} {}", route.path),
            "confidence": "authoritative",
            "data": {
                "signature": signature(route), "verbs": route.verbs, "path": route.path,
                "uri": if uri.is_empty() { "/" } else { uri }, "action": route.action.shown(),
                "controller": controller, "method": method, "name": route.name, "middleware": route.middleware,
                "withoutMiddleware": route.without_middleware, "where": route.wheres, "domain": route.domain,
                "options": route.options, "conditions": route.conditions,
            },
            "evidence": evidence(&route.source, route.line),
        }));
    }
    for item in unresolved {
        let first = item.text.lines().next().unwrap_or_default().trim();
        let label: String = if first.chars().count() > 80 {
            first.chars().take(79).chain(['…']).collect()
        } else {
            first.to_owned()
        };
        let mut signature = item.reason.clone();
        for condition in &item.conditions {
            signature.push_str(&format!(" {condition}"));
        }
        entities.push(json!({
            "id": unique(id("unresolved", app, &format!("{}:{first}", item.source))), "kind": "unresolved",
            "label": label, "confidence": "authoritative",
            "data": {"signature": signature, "text": item.text, "reason": item.reason, "conditions": item.conditions},
            "evidence": evidence(&item.source, item.line),
        }));
    }
    entities
}
