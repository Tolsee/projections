//! PHP statements and expressions, read from [`crate::lex`]'s tokens without running PHP.
//!
//! The reader knows PHP's statements (namespaces, imports, classes and their members, functions, control flow) and
//! its expressions with their precedence: literals, arrays, variables, names, calls (functions, methods, static
//! methods, `new`, anonymous classes), closures and arrow functions, property and constant access, and unary,
//! binary, ternary and assignment operators. It evaluates nothing. Each node keeps its line and byte span, so a
//! reader can quote what it didn't interpret. A statement it can't read becomes [`StmtKind::Unparsed`], spanning
//! to the statement's end, rather than failing the file; only a token the lexer can't read is an error.

use crate::lexer::{Kind, Token, lex};
use anyhow::Result;
use std::ops::Range;

mod control;
mod declarations;
mod keywords;
mod operators;
mod postfix;
mod primary;
mod statements;
mod tokens;

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub line: usize,
    pub span: Range<usize>,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    String {
        value: String,
        interpolated: bool,
    },
    Number(String),
    /// A constant or function name as written (`true`, `null`, `PHP_EOL`, `__DIR__`, `App\Models\User`).
    Name(String),
    /// A variable's name without its `$`.
    Variable(String),
    Array(Vec<Item>),
    Call {
        callee: Callee,
        args: Vec<Arg>,
    },
    Property {
        receiver: Box<Expr>,
        name: String,
        nullsafe: bool,
    },
    /// `Class::NAME` or `Class::class`.
    ClassConstant {
        class: Box<Expr>,
        name: String,
    },
    /// `Class::$name`.
    StaticProperty {
        class: Box<Expr>,
        name: String,
    },
    Index {
        target: Box<Expr>,
        index: Option<Box<Expr>>,
    },
    New {
        /// The class instantiated, or `None` for an anonymous class.
        class: Option<Box<Expr>>,
        args: Vec<Arg>,
        /// An anonymous class's declaration.
        body: Option<Box<Class>>,
    },
    Closure(Box<Function>),
    Unary {
        op: String,
        operand: Box<Expr>,
    },
    Binary {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Ternary {
        condition: Box<Expr>,
        then: Option<Box<Expr>>,
        otherwise: Box<Expr>,
    },
    Assign {
        op: String,
        target: Box<Expr>,
        value: Box<Expr>,
    },
    /// Anything else (`match`, variable variables, `list()` targets), kept only as its span.
    Other,
}

#[derive(Clone, Debug)]
pub enum Callee {
    /// `name(...)`.
    Function(String),
    /// `$receiver->name(...)` or `?->`.
    Method { receiver: Box<Expr>, name: String, nullsafe: bool },
    /// `Class::name(...)`.
    Static { class: Box<Expr>, name: String },
    /// `$callable(...)` and the like.
    Dynamic(Box<Expr>),
}

#[derive(Clone, Debug)]
pub struct Arg {
    /// A named argument's name.
    pub name: Option<String>,
    pub value: Expr,
    pub spread: bool,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub key: Option<Expr>,
    pub value: Expr,
    pub spread: bool,
}

#[derive(Clone, Debug)]
pub struct Param {
    /// Without its `$`.
    pub name: String,
    /// Its type as written, if any.
    pub kind: Option<String>,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: Option<String>,
    pub params: Vec<Param>,
    /// A closure's `use` variables, without their `$`.
    pub uses: Vec<String>,
    /// An arrow function's body is one `return` of its expression.
    pub body: Vec<Stmt>,
    pub arrow: bool,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Class {
    pub name: Option<String>,
    /// `class`, `interface`, `trait` or `enum`.
    pub kind: String,
    pub extends: Vec<String>,
    pub implements: Vec<String>,
    pub members: Vec<Member>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub enum Member {
    Method {
        function: Function,
        modifiers: Vec<String>,
    },
    Property {
        name: String,
        default: Option<Expr>,
        modifiers: Vec<String>,
        line: usize,
    },
    Constant {
        name: String,
        value: Expr,
        line: usize,
    },
    /// `use Trait;`, enum cases and anything else, by span.
    Other {
        line: usize,
        span: Range<usize>,
    },
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: usize,
    pub span: Range<usize>,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Expr(Expr),
    Return(Option<Expr>),
    /// `if`, its `elseif`s and its `else`.
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        otherwise: Option<Vec<Stmt>>,
    },
    /// `foreach`, `for`, `while`, `do` or `switch`: its keyword, its header's expressions and its body.
    Loop {
        keyword: String,
        header: Vec<Expr>,
        body: Vec<Stmt>,
    },
    Try {
        body: Vec<Stmt>,
        catches: Vec<Vec<Stmt>>,
        finally: Option<Vec<Stmt>>,
    },
    Block(Vec<Stmt>),
    Namespace {
        name: String,
        body: Option<Vec<Stmt>>,
    },
    /// `use` imports of classes: each imported name and its alias (the name's last segment unless `as` names one).
    /// `use function` and `use const` imports aren't listed.
    Use(Vec<(String, String)>),
    Class(Class),
    Function(Function),
    /// A statement read but not modeled: `declare`, `echo`, `global`, `static`, `unset`, `break`, `const` and the like.
    Other,
    /// A statement the reader couldn't read, with why.
    Unparsed(String),
}

/// Binary operators and their precedence, higher binding tighter, after PHP's.
fn binary(token: &Token) -> Option<(u8, bool)> {
    if token.kind == Kind::Name {
        return match token.text.to_ascii_lowercase().as_str() {
            "or" => Some((1, false)),
            "xor" => Some((2, false)),
            "and" => Some((3, false)),
            "instanceof" => Some((19, false)),
            _ => None,
        };
    }
    if token.kind != Kind::Punct {
        return None;
    }
    let (precedence, right) = match token.text.as_str() {
        "??" => (6, true),
        "||" => (7, false),
        "&&" => (8, false),
        "|" => (9, false),
        "^" => (10, false),
        "&" => (11, false),
        "==" | "!=" | "===" | "!==" | "<>" | "<=>" => (12, false),
        "<" | "<=" | ">" | ">=" => (13, false),
        "." => (14, false),
        "<<" | ">>" => (15, false),
        "+" | "-" => (16, false),
        "*" | "/" | "%" => (17, false),
        "**" => (20, true),
        _ => return None,
    };
    Some((precedence, right))
}

const ASSIGNMENT: u8 = 4;
const TERNARY: u8 = 5;
/// What unary operators (`!`, `-`, casts) bind their operand at.
const UNARY: u8 = 18;
/// What `include`, `require`, `print`, `yield` and `throw` take: everything up to an assignment.
const LANGUAGE_CONSTRUCT: u8 = ASSIGNMENT;

const ASSIGNMENTS: [&str; 14] = [
    "=", "+=", "-=", "*=", "/=", ".=", "%=", "**=", "??=", "&=", "|=", "^=", "<<=", ">>=",
];
const CASTS: [&str; 10] = [
    "int", "integer", "bool", "boolean", "float", "double", "string", "array", "object", "unset",
];
const MODIFIERS: [&str; 8] = ["public", "protected", "private", "static", "abstract", "final", "readonly", "var"];

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    source: &'a str,
    /// How many statements and expressions the one being read is nested in, which [`MAX_NESTING`] bounds.
    depth: usize,
}

/// How deeply statements and expressions may nest before the reader stops: past it, the statement is
/// [`StmtKind::Unparsed`], rather than the reader exhausting its stack on a pathological file.
const MAX_NESTING: usize = 128;
/// Why a statement nested past [`MAX_NESTING`] is unparsed.
const TOO_DEEP: &str = "nested too deeply to read";

type Parsed<T> = std::result::Result<T, String>;

/// A qualified name's last segment: `Route` for `Illuminate\Support\Facades\Route`.
pub fn last_segment(name: &str) -> &str {
    name.rsplit('\\').next().unwrap_or(name)
}

/// The statements of PHP `source`; only source the lexer can't read (an unterminated string, comment or heredoc) is
/// an error, naming `path` and its line.
pub fn parse(source: &str, path: &str) -> Result<Vec<Stmt>> {
    let mut tokens = lex(source, path)?;
    // Doc comments document; nothing here reads them.
    tokens.retain(|token| token.kind != Kind::DocComment);
    let mut parser = Parser {
        tokens,
        at: 0,
        source,
        depth: 0,
    };
    Ok(parser.statements_until(None))
}

#[cfg(test)]
mod tests;
