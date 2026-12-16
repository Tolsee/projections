//! Which `composer.json` files are projects, and where a path repository's directories are.

/// The file Composer reads a package's manifest from.
pub const MANIFEST: &str = "composer.json";

/// Directories whose manifests aren't the repository's projects: installed dependencies (Composer's default
/// `vendor-dir`, and npm's) and test fixtures, which hold manifests of packages a test builds (Symfony's
/// `Tests/Fixtures`, say).
const IGNORED: [&str; 6] = ["vendor", "node_modules", "fixtures", "Fixtures", "__fixtures__", "testdata"];

/// Whether `path` (relative to the extractor's root) is inside a directory whose manifests aren't projects
/// ([`IGNORED`]).
pub fn ignored(path: &str) -> bool {
    let mut segments: Vec<&str> = path.split('/').collect();
    segments.pop();
    segments.iter().any(|segment| IGNORED.contains(segment))
}

/// `relative` (a path repository's `url`) resolved against `directory` (a project's, empty for the root), with `.` and
/// `..` segments applied: `None` when it is absolute, names a home directory or a URL, or leaves the root. The root
/// itself is the empty path.
pub(crate) fn join(directory: &str, relative: &str) -> Option<String> {
    if relative.starts_with('/') || relative.starts_with('~') || relative.contains(':') || relative.contains('\\') {
        return None;
    }
    let mut parts: Vec<&str> = directory.split('/').filter(|part| !part.is_empty()).collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The characters that make a path repository's `url` a glob of directories (`packages/*`) rather than one.
const GLOB_CHARACTERS: [char; 4] = ['*', '?', '[', '{'];

/// Whether a path repository's resolved `url` is a glob.
pub(crate) fn is_glob(url: &str) -> bool {
    url.contains(GLOB_CHARACTERS)
}

/// Brace expansions read from one path repository's `url` at most: each `{a,b}` group multiplies them, so a URL of many
/// groups stops here rather than spell out every combination. Composer's own globs hold a handful.
const MOST_EXPANSIONS: usize = 256;

/// `pattern`'s brace alternatives expanded (`packages/{billing,support}` is two patterns), as PHP's `glob` with
/// `GLOB_BRACE`, which Composer's path repositories use, expands them, the first group first; at most `most` of them
/// ([`MOST_EXPANSIONS`]), so the work is bounded however many groups it writes.
fn expand(pattern: &str, most: usize) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_owned()];
    };
    let mut depth = 0;
    let close = pattern[open..].char_indices().find_map(|(at, character)| {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(open + at)
    });
    let Some(close) = close else {
        return vec![pattern.to_owned()];
    };
    let (head, body, tail) = (&pattern[..open], &pattern[open + 1..close], &pattern[close + 1..]);
    let mut alternatives = vec![];
    let (mut depth, mut start) = (0, 0);
    for (at, character) in body.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                alternatives.push(&body[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    alternatives.push(&body[start..]);
    let mut expanded = vec![];
    for alternative in alternatives {
        let remaining = most - expanded.len();
        if remaining == 0 {
            break;
        }
        expanded.extend(expand(&format!("{head}{alternative}{tail}"), remaining));
    }
    expanded
}

/// One element of a glob segment, as PHP's `glob` (`fnmatch`) reads it.
enum Token {
    /// `*`: any characters.
    Star,
    /// `?`: one character.
    Any,
    /// `[abc]`, `[a-z]`, `[!abc]` or `[^abc]`: one character of a set (or, negated, not of it), as inclusive ranges.
    Class {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    Literal(char),
}

impl Token {
    fn matches(&self, character: char) -> bool {
        match self {
            Token::Star | Token::Any => true,
            Token::Class { ranges, negated } => ranges.iter().any(|(low, high)| (*low..=*high).contains(&character)) != *negated,
            Token::Literal(literal) => *literal == character,
        }
    }
}

/// A glob segment's tokens. A `[` without a closing `]` is itself; a `]` first in a set is a member, not its end.
fn tokens(pattern: &str) -> Vec<Token> {
    let characters: Vec<char> = pattern.chars().collect();
    let mut tokens = vec![];
    let mut index = 0;
    while index < characters.len() {
        let token = match characters[index] {
            '*' => Token::Star,
            '?' => Token::Any,
            '[' => {
                let negated = matches!(characters.get(index + 1), Some('!' | '^'));
                let start = index + 1 + usize::from(negated);
                match characters.iter().skip(start + 1).position(|character| *character == ']') {
                    Some(offset) => {
                        let members = &characters[start..=start + offset];
                        index = start + offset + 1;
                        let mut ranges = vec![];
                        let mut at = 0;
                        while at < members.len() {
                            if at + 2 < members.len() && members[at + 1] == '-' {
                                ranges.push((members[at], members[at + 2]));
                                at += 3;
                            } else {
                                ranges.push((members[at], members[at]));
                                at += 1;
                            }
                        }
                        Token::Class { ranges, negated }
                    }
                    None => Token::Literal('['),
                }
            }
            literal => Token::Literal(literal),
        };
        index += 1;
        tokens.push(token);
    }
    tokens
}

/// Whether a path segment matches a glob segment's tokens. Iterative, returning only to the last `*` on a mismatch, so
/// it takes at most pattern × name steps however many stars the pattern writes.
fn segment(pattern: &[Token], name: &[char]) -> bool {
    let (mut at, mut position) = (0, 0);
    // The last `*` seen, and the name position it was taken to match up to.
    let mut star: Option<(usize, usize)> = None;
    while position < name.len() {
        match pattern.get(at) {
            Some(Token::Star) => {
                star = Some((at, position));
                at += 1;
            }
            Some(token) if token.matches(name[position]) => {
                at += 1;
                position += 1;
            }
            _ => match star {
                Some((star_at, star_position)) => {
                    at = star_at + 1;
                    position = star_position + 1;
                    star = Some((star_at, position));
                }
                None => return false,
            },
        }
    }
    pattern[at..].iter().all(|token| matches!(token, Token::Star))
}

/// Whether `directory` matches a path repository's resolved `url` glob, segment by segment, as Composer's path
/// repository finds its directories (PHP's `glob` with braces): a `*` never crosses a `/`. Only the first
/// [`MOST_EXPANSIONS`] brace expansions are tried.
pub(crate) fn glob_matches(pattern: &str, directory: &str) -> bool {
    expand(pattern, MOST_EXPANSIONS).iter().any(|pattern| {
        let patterns: Vec<&str> = pattern.split('/').collect();
        let names: Vec<&str> = directory.split('/').collect();
        patterns.len() == names.len()
            && patterns.iter().zip(&names).all(|(pattern, name)| {
                let name: Vec<char> = name.chars().collect();
                segment(&tokens(pattern), &name)
            })
    })
}

/// A project directory as its data and ID name it: `.` for the root.
pub(crate) fn shown(directory: &str) -> &str {
    if directory.is_empty() { "." } else { directory }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependencies_and_fixtures_hold_no_projects() {
        assert!(ignored("vendor/laravel/framework/composer.json"));
        assert!(ignored("src/Symfony/Component/Console/Tests/Fixtures/app/composer.json"));
        assert!(ignored("tools/node_modules/x/composer.json"));
        assert!(!ignored("composer.json"));
        assert!(!ignored("src/Illuminate/Support/composer.json"));
        assert!(!ignored("vendor.json"));
    }

    #[test]
    fn path_repositories_resolve_inside_the_repository_only() {
        assert_eq!(join("", "packages/*").as_deref(), Some("packages/*"));
        assert_eq!(join("apps/shop", "../../packages/billing").as_deref(), Some("packages/billing"));
        assert_eq!(join("apps/shop", "./").as_deref(), Some("apps/shop"));
        assert_eq!(join("apps", "../..").as_deref(), None);
        assert_eq!(join("", "/opt/packages/x"), None);
        assert_eq!(join("", "~/code/x"), None);
        assert!(is_glob("packages/*") && !is_glob("packages/billing"));
    }

    #[test]
    fn path_globs_match_as_php_s_glob_does() {
        assert!(glob_matches("packages/*", "packages/billing"));
        assert!(!glob_matches("packages/*", "packages/billing/sub"));
        assert!(glob_matches("packages/[ab]*", "packages/billing"));
        assert!(!glob_matches("packages/[ab]*", "packages/catalog"));
        assert!(glob_matches("packages/[!c]*", "packages/billing"));
        assert!(glob_matches("packages/[a-c]atalog", "packages/catalog"));
        assert!(glob_matches("packages/{billing,support}", "packages/support"));
        assert!(glob_matches("src/*/{Http,Queue}", "src/Foundation/Queue"));
        assert!(glob_matches("packages/bil?ing", "packages/billing"));
    }

    #[test]
    fn many_stars_match_in_bounded_time() {
        let pattern = format!("{}b", "*a".repeat(30));
        assert!(!glob_matches(&pattern, &"a".repeat(30)));
        assert!(glob_matches(&pattern, &format!("{}b", "a".repeat(30))));
        assert!(glob_matches("[]x]*", "]y") && glob_matches("a[", "a["));
    }

    #[test]
    fn brace_expansion_stops_at_its_bound() {
        let many = "{a,b}".repeat(30);
        assert_eq!(expand(&many, MOST_EXPANSIONS).len(), MOST_EXPANSIONS);
        assert!(glob_matches(&format!("packages/{many}"), &format!("packages/{}", "a".repeat(30))));
    }
}
