//! Declarations: `use` imports, classes and their members, parameters and functions.

use super::*;

impl Parser<'_> {
    pub(super) fn use_statement(&mut self) -> Parsed<StmtKind> {
        self.at += 1;
        let kind = if self.eat_word("function") {
            "function"
        } else if self.eat_word("const") {
            "const"
        } else {
            "class"
        };
        let mut imports = Vec::new();
        loop {
            let name = self.name()?;
            if self.is("\\") && self.peek_at(1).is_some_and(|t| t.is("{")) {
                // A group use: `use App\Models\{User, Team as Group};`.
                self.at += 2;
                let prefix = name.trim_start_matches('\\').to_owned();
                while !self.is("}") {
                    self.eat_word("function");
                    self.eat_word("const");
                    let member = self.name()?;
                    let alias = if self.eat_word("as") {
                        self.name()?
                    } else {
                        last_segment(&member).to_owned()
                    };
                    imports.push((format!("{prefix}\\{member}"), alias));
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect("}")?;
            } else {
                let alias = if self.eat_word("as") {
                    self.name()?
                } else {
                    last_segment(&name).to_owned()
                };
                imports.push((name.trim_start_matches('\\').to_owned(), alias));
            }
            if !self.eat(",") {
                break;
            }
        }
        // A trait's `use` in a class body has its own syntax; a closure's is read with the closure.
        if self.is("{") {
            self.at += 1;
            self.skip_balanced("{")?;
            return Ok(StmtKind::Other);
        }
        self.end_of_statement()?;
        if kind != "class" {
            return Ok(StmtKind::Other);
        }
        Ok(StmtKind::Use(imports))
    }

    pub(super) fn names_list(&mut self) -> Parsed<Vec<String>> {
        let mut names = vec![self.name()?];
        while self.eat(",") {
            names.push(self.name()?);
        }
        Ok(names)
    }

    /// A class, interface, trait or enum from its keyword.
    pub(super) fn class_declaration(&mut self) -> Parsed<Class> {
        let token = self.next()?;
        let kind = token.text.to_ascii_lowercase();
        let name = self.name()?;
        if kind == "enum" && self.eat(":") {
            self.name()?;
        }
        self.class_rest(Some(name), kind, token.line)
    }

    pub(super) fn class_rest(&mut self, name: Option<String>, kind: String, line: usize) -> Parsed<Class> {
        let mut extends = Vec::new();
        let mut implements = Vec::new();
        loop {
            if self.eat_word("extends") {
                extends = self.names_list()?;
            } else if self.eat_word("implements") {
                implements = self.names_list()?;
            } else {
                break;
            }
        }
        self.expect("{")?;
        let mut members = Vec::new();
        while !self.eat("}") {
            if self.peek().is_none() {
                return Err(format!("unterminated {kind} body"));
            }
            members.push(self.member()?);
        }
        Ok(Class {
            name,
            kind,
            extends,
            implements,
            members,
            line,
        })
    }

    pub(super) fn member(&mut self) -> Parsed<Member> {
        self.skip_attributes()?;
        let (start, line) = self.start();
        let mut modifiers = Vec::new();
        while let Some(token) = self.peek().filter(|t| MODIFIERS.iter().any(|m| t.is_word(m))) {
            // `static function`, `public static $x` and `private readonly Foo $x`.
            modifiers.push(token.text.to_ascii_lowercase());
            self.at += 1;
        }
        let other = |parser: &mut Self| Member::Other {
            line,
            span: start..parser.end(),
        };
        if self.is_word("use") || self.is_word("case") {
            self.recover();
            return Ok(other(self));
        }
        if self.eat_word("const") {
            // `const NAME = value;`, with an optional type before the name since PHP 8.3 (`const string TABLE = ...`,
            // `const ?int LIMIT = ...`): the name is the token just before `=`, and what comes before it the type.
            let mut ahead = 0;
            while self.peek_at(ahead).is_some_and(|t| !t.is("=") && !t.is(";")) {
                ahead += 1;
            }
            self.at += ahead.saturating_sub(1);
            let name = self.name()?;
            self.expect("=")?;
            let value = self.expr(0)?;
            while self.eat(",") {
                self.name()?;
                self.expect("=")?;
                self.expr(0)?;
            }
            self.end_of_statement()?;
            return Ok(Member::Constant { name, value, line });
        }
        if self.eat_word("function") {
            self.eat("&");
            let name = self.next()?.text;
            let function = self.function_rest(Some(name), line)?;
            return Ok(Member::Method { function, modifiers });
        }
        self.skip_type()?;
        let Some(variable) = self.peek().filter(|t| t.kind == Kind::Variable).cloned() else {
            self.recover();
            return Ok(other(self));
        };
        self.at += 1;
        let default = if self.eat("=") { Some(self.expr(0)?) } else { None };
        if self.is("{") {
            // A property's hooks.
            self.at += 1;
            self.skip_balanced("{")?;
        } else {
            while self.eat(",") {
                self.next()?;
                if self.eat("=") {
                    self.expr(0)?;
                }
            }
            self.end_of_statement()?;
        }
        Ok(Member::Property {
            name: variable.text[1..].to_owned(),
            default,
            modifiers,
            line,
        })
    }

    pub(super) fn params(&mut self) -> Parsed<Vec<Param>> {
        self.expect("(")?;
        let mut params = Vec::new();
        while !self.eat(")") {
            self.skip_attributes()?;
            while self.peek().is_some_and(|t| MODIFIERS.iter().any(|m| t.is_word(m))) {
                self.at += 1;
            }
            let kind = self.skip_type()?;
            self.eat("&");
            self.eat("...");
            let token = self.next()?;
            if token.kind != Kind::Variable {
                return Err(format!("expected a parameter, found `{}` on line {}", token.text, token.line));
            }
            let default = if self.eat("=") { Some(self.expr(0)?) } else { None };
            if self.is("{") {
                // A promoted property's hooks.
                self.at += 1;
                self.skip_balanced("{")?;
            }
            params.push(Param {
                name: token.text[1..].to_owned(),
                kind,
                default,
            });
            if !self.eat(",") {
                self.expect(")")?;
                break;
            }
        }
        Ok(params)
    }

    /// A function's parameters, `use` list, return type and body, from its `(`.
    pub(super) fn function_rest(&mut self, name: Option<String>, line: usize) -> Parsed<Function> {
        let params = self.params()?;
        let mut uses = Vec::new();
        if self.eat_word("use") {
            self.expect("(")?;
            while !self.eat(")") {
                self.eat("&");
                let token = self.next()?;
                if token.kind == Kind::Variable {
                    uses.push(token.text[1..].to_owned());
                }
                self.eat(",");
            }
        }
        if self.eat(":") {
            self.skip_type()?;
        }
        let body = if self.eat(";") {
            Vec::new()
        } else {
            self.expect("{")?;
            let body = self.statements_until(Some("}"));
            self.expect("}")?;
            body
        };
        Ok(Function {
            name,
            params,
            uses,
            body,
            arrow: false,
            line,
        })
    }
}
