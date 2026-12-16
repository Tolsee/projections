//! Reads PHP source (Laravel route files, migrations, service providers and a
//! library's classes) without PHP, Composer or the application.
//!
//! [`lex`] turns source into tokens, [`parse`] tokens into statements and
//! expressions, [`chain`] flattens fluent calls, and [`Scope::literal`]
//! evaluates the expressions written as data. Nothing is run or included: each node keeps its line and span, so a
//! reader can quote what it didn't interpret rather than guess. [`laravel`]
//! finds a repository's Laravel applications, and [`Macros`] are the methods a team adds to the router or the
//! Blueprint.

mod calls;
pub mod laravel;
pub mod lexer;
mod macros;
pub mod syntax;
mod values;

pub use calls::{Chain, Link, Root, bind, chain};
pub use lexer::{Kind, Token, lex};
pub use macros::{Macro, MacroCall, Macros};
pub use syntax::{Arg, Callee, Class, Expr, ExprKind, Function, Item, Member, Param, Stmt, StmtKind, last_segment, parse};
pub use values::{Literal, Names, Scope, normalize};
