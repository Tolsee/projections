//! Statements of a route file: expressions, `if` branches with their conditions, `foreach` over literal lists, includes, and the calls that declare routes.

use super::*;

impl Router<'_> {
    /// Runs the body of a file, function or callback: a `return` in it ends it, not what called it.
    pub fn body(&mut self, env: &mut Env, statements: &[Stmt], group: &Group) {
        self.run(env, statements, group);
        self.returned = false;
    }

    /// Runs statements, up to a `return` reached unconditionally ([`Router::returned`]).
    pub fn run(&mut self, env: &mut Env, statements: &[Stmt], group: &Group) {
        for statement in statements {
            if self.returned {
                return;
            }
            match &statement.kind {
                StmtKind::Expr(expr) => self.expr(env, expr, group),
                StmtKind::Return(Some(expr)) => {
                    // An arrow function's body, or a provider's `return $this->...`.
                    if matches!(expr.kind, ExprKind::Call { .. }) {
                        self.expr(env, expr, group);
                    }
                    self.returned = true;
                    return;
                }
                StmtKind::Return(None) => {
                    self.returned = true;
                    return;
                }
                StmtKind::If { branches, otherwise } => self.conditional(env, branches, otherwise.as_deref(), group),
                StmtKind::Loop { keyword, header, body } if keyword == "foreach" => {
                    let values = header.first().and_then(|subject| self.literal(env, subject));
                    let (Some(Literal::Array(items)), 2..=3) = (values, header.len()) else {
                        self.unresolved_statement(env, statement, "the loop's values are computed", group);
                        continue;
                    };
                    let variable = |expr: &Expr| match &expr.kind {
                        ExprKind::Variable(name) => Some(name.clone()),
                        _ => None,
                    };
                    let (key, value) = match header.len() {
                        3 => (variable(&header[1]), variable(&header[2])),
                        _ => (None, variable(&header[1])),
                    };
                    for (index, (item_key, item)) in items.iter().enumerate() {
                        if self.returned {
                            break;
                        }
                        if let Some(value) = &value {
                            env.variables.insert(value.clone(), item.clone());
                        }
                        if let Some(key) = &key {
                            let item_key = item_key.clone().unwrap_or(Literal::Number(index.to_string()));
                            env.variables.insert(key.clone(), item_key);
                        }
                        self.run(env, body, group);
                    }
                }
                StmtKind::Loop { .. } => self.unresolved_statement(env, statement, "a loop's routes depend on its values", group),
                StmtKind::Block(body) | StmtKind::Try { body, .. } => self.run(env, body, group),
                StmtKind::Unparsed(reason) => self.unresolved_statement(env, statement, reason, group),
                _ => {}
            }
        }
    }

    /// An `if`: a branch whose condition is a literal runs or not; otherwise every branch runs, its routes recorded with
    /// the condition they are under.
    pub(super) fn conditional(&mut self, env: &mut Env, branches: &[(Expr, Vec<Stmt>)], otherwise: Option<&[Stmt]>, group: &Group) {
        let mut previous: Vec<String> = Vec::new();
        for (condition, body) in branches {
            let mut under = group.clone();
            under.conditions.extend(previous.iter().map(|p| format!("if !({p})")));
            match self.literal(env, condition) {
                Some(Literal::Bool(true)) => return self.run(env, body, &under),
                Some(Literal::Bool(false)) => continue,
                _ => {}
            }
            let text = env.text(condition);
            under.conditions.push(format!("if ({text})"));
            self.run(env, body, &under);
            // A `return` in a branch that may not run doesn't end what follows the `if`.
            self.returned = false;
            previous.push(text);
        }
        if let Some(otherwise) = otherwise {
            let mut under = group.clone();
            under.conditions.extend(previous.iter().map(|p| format!("if !({p})")));
            self.run(env, otherwise, &under);
            if !previous.is_empty() {
                self.returned = false;
            }
        }
    }

    pub(super) fn expr(&mut self, env: &mut Env, expr: &Expr, group: &Group) {
        match &expr.kind {
            ExprKind::Assign { target, value, .. } => {
                if let ExprKind::Variable(name) = &target.kind {
                    match self.literal(env, value) {
                        Some(literal) => {
                            env.variables.insert(name.clone(), literal);
                            return;
                        }
                        None => {
                            env.variables.remove(name);
                        }
                    }
                }
                if matches!(value.kind, ExprKind::Call { .. }) {
                    self.expr(env, value, group);
                }
            }
            ExprKind::Unary { op, operand } if op.starts_with("require") || op.starts_with("include") => {
                match self.string(env, Some(operand)) {
                    Some(path) => self.file(&path, group, true, Some((env, expr))),
                    None => self.unresolved(env, expr, "the included file's path is computed", group),
                }
            }
            ExprKind::Call { .. } => match chain(expr) {
                Some(calls) => self.call(env, &calls, expr, group),
                None => self.unresolved(env, expr, "not a route declaration", group),
            },
            ExprKind::Closure(_) | ExprKind::Other => {}
            _ => self.unresolved(env, expr, "not a route declaration", group),
        }
    }

    pub(super) fn call(&mut self, env: &mut Env, calls: &Chain, expr: &Expr, group: &Group) {
        match calls.root {
            Root::Static(class) if env.names.is(class, ROUTE) => self.route_chain(env, calls, expr, group),
            // A route file Laravel includes with `$router` in scope, or a provider's router.
            Root::Variable("router") => self.route_chain(env, calls, expr, group),
            Root::Variable("this") if calls.links.len() == 1 => {
                let link = calls.links[0];
                match link.name.to_ascii_lowercase().as_str() {
                    // A provider's `$this->routes(function () { ... })`.
                    "routes" => match link.args.first().map(|a| &a.value.kind) {
                        Some(ExprKind::Closure(function)) => self.body(env, &function.body, group),
                        _ => self.unresolved(env, expr, "the routes callback isn't a closure", group),
                    },
                    "loadroutesfrom" => match self.string(env, link.args.first().map(|a| &a.value)) {
                        Some(path) => self.file(&path, group, true, Some((env, expr))),
                        None => self.unresolved(env, expr, "the route file's path is computed", group),
                    },
                    name if link.args.is_empty() && self.method(env, name, group) => {}
                    _ => self.unresolved(env, expr, "calls a method Projections doesn't follow", group),
                }
            }
            Root::Static(class) if class.trim_start_matches('\\').eq_ignore_ascii_case("Auth") => {
                self.unresolved(env, expr, "adds a package's routes, which aren't expanded", group)
            }
            Root::Static(class)
                if ["Broadcast", "Volt", "Folio", "Livewire", "Fortify", "Passport", "Sanctum"]
                    .iter()
                    .any(|c| class.trim_start_matches('\\').eq_ignore_ascii_case(c)) =>
            {
                self.unresolved(env, expr, "adds a package's routes, which aren't expanded", group)
            }
            // What a provider configures besides routes: rate limiters, gates, views, its parent's boot.
            Root::Static(class) if NOT_ROUTES.iter().any(|c| class.trim_start_matches('\\').eq_ignore_ascii_case(c)) => {}
            _ => self.unresolved(env, expr, "not a route declaration", group),
        }
    }

    /// A list attribute's values: `middleware('auth')`, `middleware(['auth', 'verified'])`.
    pub(super) fn list(&mut self, env: &Env, link: &Link, expr: &Expr, group: &Group, what: &str) -> Option<Vec<String>> {
        let values = self.strings(env, link);
        if values.is_none() {
            self.unresolved(env, expr, &format!("the {what} is computed"), group);
        }
        values
    }
}
