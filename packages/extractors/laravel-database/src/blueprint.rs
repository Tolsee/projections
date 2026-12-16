//! A Blueprint callback (`function (Blueprint $table) { ... }`) applied to its table: the columns it adds or
//! changes with their modifiers, the indexes and foreign keys it adds, and what it drops and renames.

use crate::columns::{self, Value as Arg};
use crate::migration::{Flow, MAX_DEPTH, Reader};
use crate::state::{Column, ForeignKey, Index, Origin, State, Table, index_name};
use projections_extractor_php_support::laravel::plural;
use projections_extractor_php_support::{
    Expr, ExprKind, Function, Link, Literal, Macro, MacroCall, Root, Stmt, StmtKind, bind, chain, parse,
};
use serde_json::{Value, json};

mod commands;
mod definitions;
use commands::*;
use definitions::*;

/// The variable a Blueprint macro's PHP calls the Blueprint.
const MACRO_BLUEPRINT: &str = "table";

/// What the callback does to the table as a whole, applied once it has run, and the table it started from.
#[derive(Default)]
struct Effects {
    drop: bool,
    rename: Option<String>,
    /// The table as it was before the callback, which its `Schema::has*` conditions query: Laravel runs the callback
    /// before it builds the Blueprint's SQL, so they see none of its commands. `None` while it creates the table.
    before: Option<Table>,
}

/// Runs the callback `function`, whose Blueprint is `$variable`, on table `name`: a new one when `create`.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    reader: &mut Reader,
    state: &mut State,
    connection: &str,
    name: &str,
    create: bool,
    function: &Function,
    variable: &str,
    origin: &Origin,
) {
    let (mut table, at) = if create {
        (Table::new(name, connection, origin.clone()), None)
    } else {
        state.table_for_change(connection, name, origin);
        let index = state.find(connection, name).unwrap_or_default();
        (state.tables.remove(index), Some(index))
    };
    let mut effects = Effects {
        before: (!create).then(|| table.clone()),
        ..Effects::default()
    };
    let saved = reader.variables.clone();
    run(reader, state, &mut table, variable, &function.body, &mut effects);
    reader.variables = saved;
    if effects.drop {
        return;
    }
    if let Some(to) = effects.rename {
        let from = table.name.clone();
        table.name = to.clone();
        for other in state.tables.iter_mut().filter(|t| t.connection == connection) {
            for key in &mut other.foreign_keys {
                if key.on.as_deref().is_some_and(|on| on.eq_ignore_ascii_case(&from)) {
                    key.on = Some(to.clone());
                }
            }
        }
    }
    match at {
        Some(index) => state.tables.insert(index.min(state.tables.len()), table),
        None => state.create(table),
    }
}

/// Applies the callback's statements to the table, until one returns: a `return` in a branch taken ends the callback.
fn run(reader: &mut Reader, state: &mut State, table: &mut Table, variable: &str, body: &[Stmt], effects: &mut Effects) -> Flow {
    for statement in body {
        let flow = match &statement.kind {
            StmtKind::Expr(expr) => {
                command(reader, state, table, variable, expr, effects);
                Flow::Next
            }
            StmtKind::If { branches, otherwise } => match taken(reader, state, effects, branches, otherwise.as_deref()) {
                Some(branch) => run(reader, state, table, variable, branch, effects),
                None => Flow::Next,
            },
            StmtKind::Block(inner) | StmtKind::Try { body: inner, .. } => run(reader, state, table, variable, inner, effects),
            // An arrow function's body is its returned expression: `fn (Blueprint $table) => $table->text('notes')`.
            StmtKind::Return(value) => {
                if let Some(expr) = value {
                    command(reader, state, table, variable, expr, effects);
                }
                Flow::Return
            }
            StmtKind::Loop { header, .. } => {
                let quoted = header.first().map_or_else(|| statement_expr(statement), Clone::clone);
                reader.unresolved(state, &quoted, "a loop's changes depend on its values");
                Flow::Next
            }
            StmtKind::Unparsed(reason) => {
                let quoted = statement_expr(statement);
                reader.unresolved(state, &quoted, reason);
                Flow::Next
            }
            _ => Flow::Next,
        };
        if flow == Flow::Return {
            return Flow::Return;
        }
    }
    Flow::Next
}

/// The branch of an `if` in the callback its conditions take, asked of the table as it was before the callback; none
/// when a condition depends on more than the schema, listed.
fn taken<'b>(
    reader: &Reader,
    state: &mut State,
    effects: &Effects,
    branches: &'b [(Expr, Vec<Stmt>)],
    otherwise: Option<&'b [Stmt]>,
) -> Option<&'b [Stmt]> {
    for (condition, branch) in branches {
        match reader.condition(state, effects.before.as_ref(), condition) {
            Some(true) => return Some(branch),
            Some(false) => {}
            None => {
                reader.unresolved(state, condition, "the condition depends on more than the schema");
                return None;
            }
        }
    }
    otherwise
}

/// A statement as an expression spanning it, to quote.
fn statement_expr(statement: &Stmt) -> Expr {
    Expr {
        kind: ExprKind::Other,
        line: statement.line,
        span: statement.span.clone(),
    }
}

fn command(reader: &mut Reader, state: &mut State, table: &mut Table, variable: &str, expr: &Expr, effects: &mut Effects) {
    if let ExprKind::Assign { target, value, .. } = &expr.kind {
        match &target.kind {
            ExprKind::Property { receiver, name, .. } if matches!(&receiver.kind, ExprKind::Variable(v) if v == variable) => {
                match reader.literal(value) {
                    Some(literal) => {
                        table.options.insert(name.clone(), json_value(&literal));
                    }
                    None => reader.unresolved(state, expr, "the table option is computed"),
                }
            }
            ExprKind::Variable(name) => match reader.literal(value) {
                Some(value) => {
                    reader.variables.insert(name.clone(), value);
                }
                None => {
                    reader.variables.remove(name);
                }
            },
            _ => reader.unresolved(state, expr, "not a Blueprint call"),
        }
        return;
    }
    let Some(calls) = chain(expr) else {
        return reader.unresolved(state, expr, "not a Blueprint call");
    };
    if !matches!(calls.root, Root::Variable(v) if v == variable) {
        return reader.unresolved(state, expr, "not a Blueprint call");
    }
    let origin = reader.origin(expr.line);
    let first = calls.links[0];
    let method = first.name.to_ascii_lowercase();
    if let Some(params) = columns::params(&method) {
        return column(reader, state, table, &calls.links, params, expr, &origin);
    }
    let fail = |reader: &Reader, state: &mut State, reason: &str| reader.unresolved(state, expr, reason);
    match method.as_str() {
        "primary" | "unique" | "index" | "fulltext" | "spatialindex" | "rawindex" => {
            if let Err(reason) = index_command(reader, table, &method, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "foreign" => {
            if let Err(reason) = foreign_command(reader, table, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "dropprimary" | "dropunique" | "dropindex" | "dropfulltext" | "dropspatialindex" | "dropforeign" => {
            if let Err(reason) = drop_index_command(reader, state, table, &method, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "dropconstrainedforeignid" | "dropforeignidfor" | "dropconstrainedforeignidfor" => {
            if let Err(reason) = drop_foreign_id_command(reader, state, table, &method, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "dropcolumn" => {
            if let Err(reason) = drop_column_command(reader, state, table, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "renamecolumn" | "renameindex" => {
            if let Err(reason) = rename_command(reader, state, table, &method, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "dropmorphs" => {
            if let Err(reason) = drop_morphs_command(reader, state, table, &calls.links, origin) {
                fail(reader, state, &reason)
            }
        }
        "droptimestamps" | "droptimestampstz" | "dropdatetimes" => {
            drop_columns(state, table, &["created_at".into(), "updated_at".into()], &origin)
        }
        "dropsoftdeletes" | "dropsoftdeletestz" | "dropsoftdeletesdatetime" => {
            let column = reader
                .string(first.args.first().map(|a| &a.value))
                .unwrap_or_else(|| "deleted_at".into());
            drop_columns(state, table, &[column], &origin)
        }
        "dropremembertoken" => drop_columns(state, table, &["remember_token".into()], &origin),
        "drop" | "dropifexists" => effects.drop = true,
        "rename" => match reader.string(first.args.first().map(|a| &a.value)) {
            Some(to) => effects.rename = Some(to),
            None => fail(reader, state, "the new name is computed"),
        },
        "comment" | "engine" | "charset" | "collation" => match reader.string(first.args.first().map(|a| &a.value)) {
            Some(value) => {
                table.options.insert(method.clone(), json!(value));
            }
            None => fail(reader, state, "the table option is computed"),
        },
        "temporary" => {
            table.options.insert("temporary".into(), json!(true));
        }
        "create" => {}
        _ => match reader.macros.get(first.name) {
            Some(expand) if calls.links.len() == 1 => expand_macro(reader, state, table, expand, &first, expr, effects),
            Some(_) => fail(reader, state, "calls a method on what a macro adds"),
            None => fail(reader, state, "a Blueprint method Projections doesn't apply"),
        },
    }
}

/// A team's `Blueprint::macro` call: what its macro `expand` expands `link`'s call to, applied to the table with the
/// Blueprint as `$table`, at the call's line. What it can't apply is listed as unresolved there.
fn expand_macro(
    reader: &mut Reader,
    state: &mut State,
    table: &mut Table,
    expand: &Macro,
    link: &Link,
    expr: &Expr,
    effects: &mut Effects,
) {
    if link.args.iter().any(|arg| arg.spread) {
        return reader.unresolved(state, expr, "spreads its arguments, so its macro can't tell which is which");
    }
    let call = MacroCall {
        name: link.name,
        names: link.args.iter().map(|arg| arg.name.clone()).collect(),
        arguments: link
            .args
            .iter()
            .map(|arg| reader.source.get(arg.value.span.clone()).unwrap_or_default().to_owned())
            .collect(),
        literals: link.args.iter().map(|arg| reader.literal(&arg.value)).collect(),
    };
    let source = match expand.expand(&call) {
        Ok(source) => source,
        Err(reason) => return reader.unresolved(state, expr, &reason),
    };
    let statements = match parse(&source, reader.path) {
        Ok(statements) => statements,
        Err(error) => return reader.unresolved(state, expr, &format!("its macro's PHP Projections can't read: {error}")),
    };
    if reader.depth >= MAX_DEPTH {
        return reader.unresolved(state, expr, "the macro expands to itself");
    }
    let mut expanded = Reader {
        path: reader.path,
        source: &source,
        names: reader.names.clone(),
        variables: reader.variables.clone(),
        properties: reader.properties.clone(),
        methods: reader.methods.clone(),
        connection: reader.connection.clone(),
        depth: reader.depth + 1,
        macros: reader.macros,
        at: Some(reader.at.unwrap_or(expr.line)),
    };
    run(&mut expanded, state, table, MACRO_BLUEPRINT, &statements, effects);
}
