//! Writes a run of tokens (a type, a default, a constant's value, an attribute) as normalized text, so reformatting
//! the source (line breaks, spacing) never changes a signature: types without spaces (`?int`, `(A&B)|null`), and
//! expressions spaced as PSR-12 writes them (`['a' => 1, 'b' => self::B]`, `-1`, `new Clock()`).

use crate::lex::{Kind, Token};

/// A type as PHP writes it, without spaces: `?Foo`, `int|string`, `(Countable&Traversable)|null`.
pub fn type_text(tokens: &[Token]) -> String {
    tokens.iter().map(|token| token.text.as_str()).collect()
}

/// Symbols written without a space on either side.
const TIGHT: [&str; 4] = ["::", "->", "?->", "\\"];

/// Symbols after which the next token follows without a space.
const OPENING: [&str; 3] = ["(", "[", "#["];

/// Symbols written without a space before them.
const CLOSING: [&str; 4] = [")", "]", ",", ";"];

/// Whether `token`, coming after `previous`, is a unary operator: one that starts an operand rather than joining two.
fn unary(previous: Option<&Token>, token: &Token) -> bool {
    if !matches!(token.text.as_str(), "-" | "+" | "!" | "~" | "@" | "&" | "...") || token.kind != Kind::Symbol {
        return false;
    }
    match previous {
        None => true,
        Some(previous) => previous.kind == Kind::Symbol && !matches!(previous.text.as_str(), ")" | "]"),
    }
}

/// Whether a `:` after `index` names an argument (`message: 'x'`): it follows a name that follows `(` or `,`.
fn named_argument(tokens: &[Token], index: usize) -> bool {
    index >= 1 && tokens[index - 1].kind == Kind::Name && (index == 1 || matches!(tokens[index - 2].text.as_str(), "(" | ","))
}

/// An expression as normalized text.
pub fn expression(tokens: &[Token]) -> String {
    let mut written = String::new();
    let mut unary_before = false;
    for (index, token) in tokens.iter().enumerate() {
        let previous = index.checked_sub(1).map(|at| &tokens[at]);
        let is_unary = unary(previous, token);
        let space = match previous {
            None => false,
            Some(previous) => {
                !(unary_before
                    || (previous.kind == Kind::Symbol
                        && (OPENING.contains(&previous.text.as_str()) || TIGHT.contains(&previous.text.as_str())))
                    || (token.kind == Kind::Symbol && (CLOSING.contains(&token.text.as_str()) || TIGHT.contains(&token.text.as_str())))
                    || (token.is("(") && matches!(previous.kind, Kind::Name | Kind::Variable) && !keyword_before_parenthesis(previous))
                    || (token.is("(") && previous.kind == Kind::Symbol && matches!(previous.text.as_str(), ")" | "]"))
                    || (token.is("[") && previous.kind != Kind::Symbol)
                    || (token.is("[") && matches!(previous.text.as_str(), ")" | "]"))
                    || (token.is(":") && named_argument(tokens, index)))
            }
        };
        if space {
            written.push(' ');
        }
        if token.kind == Kind::Variable {
            written.push('$');
        }
        written.push_str(&token.text);
        unary_before = is_unary;
    }
    written
}

/// Whether a `(` after the name `previous` is a construct's rather than a call's (`fn ($x)`, `array (`… is a call):
/// keywords PSR-12 spaces before a parenthesis.
fn keyword_before_parenthesis(previous: &Token) -> bool {
    ["fn", "function", "use", "match", "new", "instanceof", "and", "or", "xor"]
        .iter()
        .any(|keyword| previous.is(keyword))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::tokens;

    fn written(source: &str) -> String {
        let found = tokens(&format!("<?php {source}")).unwrap();
        expression(&found)
    }

    #[test]
    fn expressions_are_spaced_the_same_however_written() {
        assert_eq!(written("[ 'a'=>1,'b' =>[ -2 , self :: B ] ]"), "['a' => 1, 'b' => [-2, self::B]]");
        assert_eq!(written("new  \\Acme\\Clock( 'utc' )"), "new \\Acme\\Clock('utc')");
        assert_eq!(
            written("Deprecated( message:'Use post()', since : '2.0')"),
            "Deprecated(message: 'Use post()', since: '2.0')"
        );
        assert_eq!(written("PHP_INT_MAX-1<<2"), "PHP_INT_MAX - 1 << 2");
        assert_eq!(written("$a ?!$b:(int)$c"), "$a ? !$b : (int) $c");
    }

    #[test]
    fn types_are_written_without_spaces() {
        let found = tokens("<?php ( Countable & Traversable ) | null").unwrap();
        assert_eq!(type_text(&found), "(Countable&Traversable)|null");
    }
}
