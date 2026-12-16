//! A migration file's `up()`, applied to the schema: the `Schema` facade's calls (`create`, `table`, `drop`,
//! `dropIfExists`, `rename`, `dropColumns`), conditions on what exists (`Schema::hasTable`, `hasColumn`), and calls to
//! the migration's own methods. What it can't follow is listed, never guessed.

use crate::blueprint;
use crate::state::{Origin, State, Unresolved};
use projections_extractor_php_support::{
    Expr, ExprKind, Function, Literal, Macros, Member, Names, Root, Scope, Stmt, StmtKind, bind, chain, parse,
};
use std::collections::BTreeMap;

mod conditions;
mod facade;

const SCHEMA: &str = "Illuminate\\Support\\Facades\\Schema";
const DB: &str = "Illuminate\\Support\\Facades\\DB";
/// How deeply a migration's methods may call each other before the reader stops following them.
pub(crate) const MAX_DEPTH: usize = 8;
/// The longest an unresolved statement is quoted, in characters.
const QUOTE_LENGTH: usize = 400;

/// Whether the statements after one run: a `return` ends the method or callback it is in, however deeply nested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Next,
    Return,
}

/// What a migration's statements are read in.
pub struct Reader<'a> {
    pub path: &'a str,
    pub source: &'a str,
    pub names: Names,
    pub variables: BTreeMap<String, Literal>,
    /// The migration's properties with literal defaults (`$this->table`).
    pub properties: BTreeMap<String, Literal>,
    /// The migration's methods, by lowercase name.
    pub methods: BTreeMap<String, &'a Function>,
    /// The migration's `$connection`, or `""`.
    pub connection: String,
    pub depth: usize,
    /// The team's `Blueprint::macro`s: a Blueprint method Laravel doesn't have applies what its macro does.
    pub macros: &'a Macros,
    /// The line of the macro call being read, which what it expands to is at; `None` outside a macro.
    pub at: Option<usize>,
}

impl Reader<'_> {
    pub fn origin(&self, line: usize) -> Origin {
        Origin {
            source: self.path.to_owned(),
            line: self.at.unwrap_or(line),
        }
    }

    /// An expression's source, with its whitespace collapsed, cut short when long.
    pub fn text(&self, expr: &Expr) -> String {
        let text = self.source.get(expr.span.clone()).unwrap_or_default();
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.chars().count() > QUOTE_LENGTH {
            collapsed.chars().take(QUOTE_LENGTH - 1).chain(['…']).collect()
        } else {
            collapsed
        }
    }

    pub fn literal(&self, expr: &Expr) -> Option<Literal> {
        if let ExprKind::Property { receiver, name, .. } = &expr.kind
            && matches!(&receiver.kind, ExprKind::Variable(this) if this == "this")
        {
            return self.properties.get(name).cloned();
        }
        let scope = Scope {
            names: &self.names,
            variables: &self.variables,
            directory: self.path.rsplit_once('/').map_or("", |(directory, _)| directory),
        };
        scope.literal(expr)
    }

    pub fn string(&self, expr: Option<&Expr>) -> Option<String> {
        self.literal(expr?)?.to_text()
    }

    /// A string or a list of strings: `'email'`, `['first', 'last']`.
    pub fn strings(&self, expr: Option<&Expr>) -> Option<Vec<String>> {
        self.literal(expr?)?.strings()
    }

    pub fn unresolved(&self, state: &mut State, expr: &Expr, reason: &str) {
        state.unresolved.push(Unresolved {
            text: self.text(expr),
            reason: reason.to_owned(),
            origin: self.origin(expr.line),
        });
    }

    fn unresolved_statement(&self, state: &mut State, statement: &Stmt, reason: &str) {
        let text = self.source.get(statement.span.clone()).unwrap_or_default();
        let first = text.lines().next().unwrap_or_default().trim().to_owned();
        state.unresolved.push(Unresolved {
            text: first,
            reason: reason.to_owned(),
            origin: self.origin(statement.line),
        });
    }

    /// Applies statements to the schema, until one returns: a `return` in a branch taken ends the method it is in.
    pub fn run(&mut self, state: &mut State, statements: &[Stmt]) -> Flow {
        for statement in statements {
            let flow = match &statement.kind {
                StmtKind::Expr(expr) => {
                    self.expr(state, expr);
                    Flow::Next
                }
                StmtKind::If { branches, otherwise } => self.branch(state, statement, branches, otherwise.as_deref()),
                StmtKind::Block(body) => self.run(state, body),
                StmtKind::Try { body, .. } => self.run(state, body),
                StmtKind::Return(_) => Flow::Return,
                StmtKind::Loop { .. } => {
                    self.unresolved_statement(state, statement, "a loop's changes depend on its values");
                    Flow::Next
                }
                StmtKind::Unparsed(reason) => {
                    self.unresolved_statement(state, statement, reason);
                    Flow::Next
                }
                StmtKind::Other | StmtKind::Use(_) | StmtKind::Namespace { .. } | StmtKind::Class(_) | StmtKind::Function(_) => Flow::Next,
            };
            if flow == Flow::Return {
                return Flow::Return;
            }
        }
        Flow::Next
    }

    /// An `if`: the branch its conditions on the schema take, or, when a condition depends on more, none, listed.
    fn branch(&mut self, state: &mut State, statement: &Stmt, branches: &[(Expr, Vec<Stmt>)], otherwise: Option<&[Stmt]>) -> Flow {
        let mut taken = None;
        for (condition, body) in branches {
            match self.condition(state, None, condition) {
                Some(true) => {
                    taken = Some(body.as_slice());
                    break;
                }
                Some(false) => {}
                None => {
                    self.unresolved_statement(state, statement, "the condition depends on more than the schema");
                    return Flow::Next;
                }
            }
        }
        match taken.or(otherwise) {
            Some(body) => self.run(state, body),
            None => Flow::Next,
        }
    }

    fn expr(&mut self, state: &mut State, expr: &Expr) {
        if let ExprKind::Assign { op, target, value } = &expr.kind {
            if let ExprKind::Variable(name) = &target.kind {
                match (op.as_str(), self.literal(value)) {
                    ("=", Some(value)) => {
                        self.variables.insert(name.clone(), value);
                    }
                    _ => {
                        self.variables.remove(name);
                    }
                }
            }
            // An assignment changes no schema, unless its value does.
            if matches!(value.kind, ExprKind::Call { .. }) {
                self.expr(state, value);
            }
            return;
        }
        let Some(calls) = chain(expr) else {
            self.unresolved(state, expr, "not a schema builder call");
            return;
        };
        if let Some((connection, link)) = self.schema_call(&calls) {
            self.schema(state, &connection, link, expr);
            return;
        }
        match calls.root {
            Root::Static(class) if self.names.is(class, DB) => {
                let first = calls.links[0].name.to_ascii_lowercase();
                if matches!(first.as_str(), "table" | "insert" | "update" | "delete" | "query") {
                    self.skip(state, expr, "changes rows, not the schema");
                } else {
                    self.unresolved(state, expr, "runs SQL, which Projections doesn't interpret");
                }
            }
            Root::Variable("this") if calls.links.len() == 1 => {
                let link = calls.links[0];
                match self.methods.get(&link.name.to_ascii_lowercase()).copied() {
                    Some(function) if link.args.is_empty() && function.params.is_empty() && self.depth < MAX_DEPTH => {
                        let saved = std::mem::take(&mut self.variables);
                        self.depth += 1;
                        self.run(state, &function.body);
                        self.depth -= 1;
                        self.variables = saved;
                    }
                    _ => self.unresolved(state, expr, "calls a method with arguments"),
                }
            }
            Root::Static(class)
                if ["Artisan", "Log", "Cache", "Config"]
                    .iter()
                    .any(|c| class.trim_start_matches('\\') == *c)
                    || class.ends_with("Seeder") =>
            {
                self.skip(state, expr, "changes no schema Projections reads")
            }
            _ => self.unresolved(state, expr, "not a schema builder call"),
        }
    }

    fn skip(&self, state: &mut State, expr: &Expr, reason: &str) {
        state.skipped.push(Unresolved {
            text: self.text(expr),
            reason: reason.to_owned(),
            origin: self.origin(expr.line),
        });
    }

    /// The body of a closure passed as a callback, and its first parameter's name.
    pub fn callback(expr: Option<&Expr>) -> Option<(&Function, Option<&str>)> {
        match &expr?.kind {
            ExprKind::Closure(function) => Some((function, function.params.first().map(|p| p.name.as_str()))),
            _ => None,
        }
    }
}

/// The class a migration file returns or declares, and the `up()` it runs.
fn migration_class(statements: &[Stmt]) -> Option<&projections_extractor_php_support::Class> {
    for statement in statements {
        let class = match &statement.kind {
            StmtKind::Return(Some(Expr {
                kind: ExprKind::New { body: Some(class), .. },
                ..
            })) => Some(class.as_ref()),
            StmtKind::Class(class) => Some(class),
            StmtKind::Namespace { body: Some(body), .. } => migration_class(body),
            _ => None,
        };
        if let Some(class) = class.filter(|class| {
            class.members.iter().any(
                |m| matches!(m, Member::Method { function, .. } if function.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("up"))),
            )
        }) {
            return Some(class);
        }
    }
    None
}

/// Applies the migration at `path` to `state`; an error only when PHP's lexer can't read the file.
/// Applies the migration at `path`, whose contents are `source`, to `state`, with the team's Blueprint `macros`.
pub fn apply(state: &mut State, path: &str, source: &str, macros: &Macros) -> anyhow::Result<()> {
    let statements = parse(source, path)?;
    let Some(class) = migration_class(&statements) else {
        state.unresolved.push(Unresolved {
            text: path.rsplit('/').next().unwrap_or(path).to_owned(),
            reason: "the file declares no migration class with an up() method".into(),
            origin: Origin {
                source: path.to_owned(),
                line: 1,
            },
        });
        return Ok(());
    };
    let names = Names::of(&statements);
    let mut reader = Reader {
        path,
        source,
        names,
        variables: BTreeMap::new(),
        properties: BTreeMap::new(),
        methods: BTreeMap::new(),
        connection: String::new(),
        depth: 0,
        macros,
        at: None,
    };
    for member in &class.members {
        match member {
            Member::Property {
                name,
                default: Some(default),
                ..
            } => {
                if let Some(value) = reader.literal(default) {
                    reader.properties.insert(name.clone(), value);
                }
            }
            Member::Method { function, .. } => {
                if let Some(name) = &function.name {
                    reader.methods.insert(name.to_ascii_lowercase(), function);
                }
            }
            _ => {}
        }
    }
    if let Some(connection) = reader.properties.get("connection").and_then(Literal::to_text) {
        reader.connection = connection;
    }
    let up = reader.methods["up"];
    reader.run(state, &up.body);
    Ok(())
}
