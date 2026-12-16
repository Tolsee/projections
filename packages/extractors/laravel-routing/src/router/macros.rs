//! A team's `Route::macro`s: a call to one is read as the PHP its macro expands to, in the call's group.

use super::*;

impl Router<'_> {
    /// Reads what the macro `expand` expands `link`'s call to, in `group` (the call's own group with the attributes
    /// chained before it). The routes it declares, and what it can't expand, are at the call's line.
    pub(super) fn expand(&mut self, env: &mut Env, expand: &Macro, link: &Link, expr: &Expr, group: &Group) {
        if link.args.iter().any(|arg| arg.spread) {
            return self.unresolved(env, expr, "spreads its arguments, so its macro can't tell which is which", group);
        }
        let call = MacroCall {
            name: link.name,
            names: link.args.iter().map(|arg| arg.name.clone()).collect(),
            arguments: link
                .args
                .iter()
                .map(|arg| env.source.get(arg.value.span.clone()).unwrap_or_default().to_owned())
                .collect(),
            literals: link.args.iter().map(|arg| self.literal(env, &arg.value)).collect(),
        };
        let source = match expand.expand(&call) {
            Ok(source) => source,
            Err(reason) => return self.unresolved(env, expr, &reason, group),
        };
        let statements = match parse(&source, env.path) {
            Ok(statements) => statements,
            Err(error) => return self.unresolved(env, expr, &format!("its macro's PHP Projections can't read: {error}"), group),
        };
        if self.depth >= MAX_DEPTH {
            return self.unresolved(env, expr, "the macro expands to itself", group);
        }
        let mut expanded = Env {
            path: env.path,
            source: &source,
            names: env.names,
            variables: env.variables.clone(),
            properties: env.properties.clone(),
            methods: env.methods.clone(),
        };
        let (routes, listed) = (self.out.routes.len(), self.out.unresolved.len());
        self.depth += 1;
        self.body(&mut expanded, &statements, group);
        self.depth -= 1;
        for route in &mut self.out.routes[routes..] {
            route.line = expr.line;
        }
        for unresolved in &mut self.out.unresolved[listed..] {
            unresolved.line = expr.line;
        }
    }
}
