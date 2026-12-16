//! Fluent method chains and their arguments, as Laravel's builders are called: `Route::middleware('auth')->prefix('admin')
//! ->group(...)` and `$table->string('email')->nullable()->unique()`.

use crate::syntax::{Arg, Callee, Expr, ExprKind};

/// What a chain starts from.
#[derive(Clone, Copy, Debug)]
pub enum Root<'a> {
    /// `Class::first(...)`: the class as written.
    Static(&'a str),
    /// `$name->first(...)`: the variable's name.
    Variable(&'a str),
    /// `name(...)`, a function call.
    Function(&'a str),
    /// Anything else the first call is made on.
    Other(&'a Expr),
}

/// One call of a chain.
#[derive(Clone, Copy, Debug)]
pub struct Link<'a> {
    pub name: &'a str,
    pub args: &'a [Arg],
    /// The call expression, up to and including this call.
    pub expr: &'a Expr,
}

/// A chain of calls, first to last.
#[derive(Clone, Debug)]
pub struct Chain<'a> {
    pub root: Root<'a>,
    pub links: Vec<Link<'a>>,
}

impl<'a> Chain<'a> {
    /// The calls named `name`.
    pub fn named(&self, name: &str) -> impl Iterator<Item = &Link<'a>> {
        self.links.iter().filter(move |link| link.name.eq_ignore_ascii_case(name))
    }

    pub fn last(&self) -> Option<&Link<'a>> {
        self.links.last()
    }
}

/// `expr` as a chain of calls: `A::b()->c()->d()` is `Static("A")` then `b`, `c` and `d`. `None` unless it ends in a
/// call.
pub fn chain(expr: &Expr) -> Option<Chain<'_>> {
    let mut links = Vec::new();
    let mut at = expr;
    let root = loop {
        let ExprKind::Call { callee, args } = &at.kind else {
            break match &at.kind {
                ExprKind::Variable(name) => Root::Variable(name),
                _ => Root::Other(at),
            };
        };
        match callee {
            Callee::Method { receiver, name, .. } => {
                links.push(Link { name, args, expr: at });
                at = receiver;
            }
            Callee::Static { class, name } => {
                links.push(Link { name, args, expr: at });
                break match &class.kind {
                    ExprKind::Name(class) => Root::Static(class),
                    _ => Root::Other(class),
                };
            }
            Callee::Function(name) => {
                links.push(Link { name, args, expr: at });
                break Root::Function(name);
            }
            Callee::Dynamic(_) => return None,
        }
    };
    if links.is_empty() {
        return None;
    }
    links.reverse();
    Some(Chain { root, links })
}

/// `args` bound to `params` as PHP binds them: positional arguments in order, then named ones by name. `None` when an
/// argument is spread (`...$columns`) or names no parameter.
pub fn bind<'a>(args: &'a [Arg], params: &[&str]) -> Option<Vec<Option<&'a Expr>>> {
    let mut bound: Vec<Option<&Expr>> = vec![None; params.len()];
    let mut position = 0;
    for arg in args {
        if arg.spread {
            return None;
        }
        let index = match &arg.name {
            Some(name) => params.iter().position(|param| param == name)?,
            None => {
                let index = position;
                position += 1;
                if index >= params.len() {
                    return None;
                }
                index
            }
        };
        bound[index] = Some(&arg.value);
    }
    Some(bound)
}

#[cfg(test)]
mod tests {
    use super::{Root, bind, chain};
    use crate::syntax::{StmtKind, parse};

    #[test]
    fn flattens_chains_and_binds_arguments() {
        let statements = parse(
            "<?php Route::middleware('auth')->prefix('admin')->group(fn () => null); $table->string('email', length: 100)->nullable();",
            "routes/web.php",
        )
        .unwrap();
        let exprs: Vec<_> = statements
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Expr(e) => Some(e),
                _ => None,
            })
            .collect();
        let route = chain(exprs[0]).unwrap();
        assert!(matches!(route.root, Root::Static("Route")));
        let names: Vec<&str> = route.links.iter().map(|l| l.name).collect();
        assert_eq!(names, ["middleware", "prefix", "group"]);
        let column = chain(exprs[1]).unwrap();
        assert!(matches!(column.root, Root::Variable("table")));
        let bound = bind(column.links[0].args, &["column", "length"]).unwrap();
        assert!(bound.iter().all(Option::is_some));
        assert!(bind(column.links[0].args, &["column"]).is_none());
        assert_eq!(column.named("NULLABLE").count(), 1);
    }
}
