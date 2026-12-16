//! The declarations the parser reads, as PHP declares them.

use crate::lex::Token;

/// What a declaration's doc comment says about its API: `@deprecated` (with its text), `@internal` and `@api`, which
/// the built-in reads, and every tag's name, for a team's own (`@experimental`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub deprecated: Option<String>,
    pub internal: bool,
    pub api: bool,
    /// Every tag's name, without its `@`, in the order the comment writes them.
    pub tags: Vec<String>,
}

impl Doc {
    /// The tags of a doc comment (`/** … */`), each at the start of a line after its `*`.
    pub fn read(comment: Option<&str>) -> Doc {
        let mut doc = Doc::default();
        let Some(comment) = comment else {
            return doc;
        };
        let body = comment.trim_start_matches("/**").trim_end_matches("*/");
        for line in body.lines() {
            let line = line.trim().trim_start_matches('*').trim();
            let Some(tag) = line.strip_prefix('@') else {
                continue;
            };
            let (name, rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            doc.tags.push(name.to_owned());
            match name {
                "deprecated" => doc.deprecated = Some(rest.trim().to_owned()),
                "internal" => doc.internal = true,
                "api" => doc.api = true,
                _ => {}
            }
        }
        doc
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Visibility {
    Public,
    Protected,
    Private,
}

impl Visibility {
    pub fn named(token: Option<&Token>) -> Option<Visibility> {
        let token = token?;
        [
            ("public", Visibility::Public),
            ("protected", Visibility::Protected),
            ("private", Visibility::Private),
        ]
        .into_iter()
        .find_map(|(keyword, visibility)| token.is(keyword).then_some(visibility))
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Protected => "protected",
            Visibility::Private => "private",
        }
    }
}

/// A declaration's modifiers. A member without a visibility is public.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modifiers {
    pub visibility: Option<Visibility>,
    /// Asymmetric visibility's write side: `private(set)`.
    pub set: Option<Visibility>,
    pub static_: bool,
    pub abstract_: bool,
    pub final_: bool,
    pub readonly: bool,
}

impl Modifiers {
    pub fn visibility(&self) -> Visibility {
        self.visibility.unwrap_or(Visibility::Public)
    }
}

/// What every declaration has: its name, the line of its name, its doc comment's tags and its attributes, each
/// written as `#[Name(arguments)]`.
#[derive(Clone, Debug, Default)]
pub struct Declared {
    pub name: String,
    pub line: usize,
    pub doc: Doc,
    pub attributes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub name: String,
    pub line: usize,
    pub written_type: Option<String>,
    pub default: Option<String>,
    pub by_reference: bool,
    pub variadic: bool,
    pub attributes: Vec<String>,
    /// A promoted constructor parameter's modifiers, which make it a property too.
    pub promotion: Option<Modifiers>,
    pub doc: Doc,
}

#[derive(Clone, Debug)]
pub struct Callable {
    /// It returns by reference: `function &get()`.
    pub by_reference: bool,
    pub parameters: Vec<Parameter>,
    pub returns: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Method {
    pub declared: Declared,
    pub modifiers: Modifiers,
    pub callable: Callable,
}

#[derive(Clone, Debug)]
pub struct Property {
    pub declared: Declared,
    pub modifiers: Modifiers,
    pub written_type: Option<String>,
    pub default: Option<String>,
    /// The hooks it declares (`get`, `set`), when it has a hook block.
    pub hooks: Option<Vec<String>>,
    pub promoted: bool,
}

#[derive(Clone, Debug)]
pub struct Constant {
    pub declared: Declared,
    pub modifiers: Modifiers,
    pub written_type: Option<String>,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct Case {
    pub declared: Declared,
    pub value: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Member {
    Method(Method),
    Property(Property),
    Constant(Constant),
    Case(Case),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ClassKind {
    #[default]
    Class,
    Interface,
    Trait,
    Enum,
}

impl ClassKind {
    pub fn named(keyword: &str) -> Option<ClassKind> {
        match keyword {
            "class" => Some(ClassKind::Class),
            "interface" => Some(ClassKind::Interface),
            "trait" => Some(ClassKind::Trait),
            "enum" => Some(ClassKind::Enum),
            _ => None,
        }
    }

    pub fn keyword(self) -> &'static str {
        match self {
            ClassKind::Class => "class",
            ClassKind::Interface => "interface",
            ClassKind::Trait => "trait",
            ClassKind::Enum => "enum",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ClassLike {
    pub declared: Declared,
    pub kind: ClassKind,
    pub modifiers: Modifiers,
    /// An enum's backing type: `string` or `int`.
    pub backing: Option<String>,
    pub extends: Vec<String>,
    pub implements: Vec<String>,
    pub traits: Vec<String>,
    pub members: Vec<Member>,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub declared: Declared,
    pub callable: Callable,
}

/// A namespace's `const NAME = value;`.
#[derive(Clone, Debug)]
pub struct NamespaceConstant {
    pub declared: Declared,
    pub value: String,
}

#[derive(Clone, Debug)]
pub enum Item {
    Class(ClassLike),
    Function(Function),
    Constant(NamespaceConstant),
}

/// A declaration and the namespace it is in; the global namespace is empty.
#[derive(Clone, Debug)]
pub struct Declaration {
    pub namespace: String,
    pub item: Item,
}
