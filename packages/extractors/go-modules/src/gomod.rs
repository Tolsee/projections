//! A `go.mod` as the go command reads it: its directives, alone or in
//! parenthesized blocks, with quoted or bare tokens and `//` comments, of
//! which `// indirect` marks a requirement the main module doesn't import itself.

use anyhow::{Result, bail};

/// `require path version`, with whether its comment marks it `// indirect`, and its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Require {
    pub path: String,
    pub version: String,
    pub indirect: bool,
    pub line: usize,
}

/// `replace old [version] => new [version]`: a new without a version is a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replace {
    pub old: String,
    pub old_version: Option<String>,
    pub new: String,
    pub new_version: Option<String>,
    pub line: usize,
}

/// A `go.mod`'s directives the graph reads.
#[derive(Debug, Default)]
pub struct GoMod {
    pub module: Option<String>,
    pub go: Option<String>,
    pub toolchain: Option<String>,
    pub requires: Vec<Require>,
    pub replaces: Vec<Replace>,
    /// `exclude path version`, as `path@version`.
    pub excludes: Vec<String>,
    /// `tool` packages (Go 1.24).
    pub tools: Vec<String>,
}

/// A line's tokens (quoted strings unquoted) and its trailing comment, trimmed.
fn tokens(text: &str, line: usize) -> Result<(Vec<String>, Option<String>)> {
    let mut tokens = vec![];
    let mut chars = text.char_indices().peekable();
    while let Some(&(at, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if text[at..].starts_with("//") {
            return Ok((tokens, Some(text[at + 2..].trim().to_owned())));
        } else if c == '"' {
            chars.next();
            let mut token = String::new();
            loop {
                match chars.next() {
                    Some((_, '"')) => break,
                    Some((_, '\\')) => match chars.next() {
                        Some((_, escaped)) => token.push(escaped),
                        None => bail!("line {line}: unterminated string"),
                    },
                    Some((_, c)) => token.push(c),
                    None => bail!("line {line}: unterminated string"),
                }
            }
            tokens.push(token);
        } else if c == '`' {
            chars.next();
            let mut token = String::new();
            loop {
                match chars.next() {
                    Some((_, '`')) => break,
                    Some((_, c)) => token.push(c),
                    None => bail!("line {line}: unterminated string"),
                }
            }
            tokens.push(token);
        } else if c == '(' || c == ')' {
            chars.next();
            tokens.push(c.to_string());
        } else {
            let mut token = String::new();
            while let Some(&(at, c)) = chars.peek() {
                if c.is_whitespace() || c == '"' || c == '`' || c == '(' || c == ')' || text[at..].starts_with("//") {
                    break;
                }
                token.push(c);
                chars.next();
            }
            tokens.push(token);
        }
    }
    Ok((tokens, None))
}

/// Whether a comment marks its requirement indirect: `// indirect`, or `// indirect; …` as `go mod` writes it.
fn indirect(comment: Option<&str>) -> bool {
    comment.is_some_and(|comment| comment == "indirect" || comment.starts_with("indirect;"))
}

/// Reads a `go.mod`: an error names the line of a directive it can't read, or a block never closed.
pub fn parse(text: &str) -> Result<GoMod> {
    let mut gomod = GoMod::default();
    let mut block: Option<String> = None;
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let (mut tokens, comment) = tokens(raw.trim_end_matches('\r'), line)?;
        if tokens.is_empty() {
            continue;
        }
        let verb = match &block {
            Some(_) if tokens == [")"] => {
                block = None;
                continue;
            }
            Some(verb) => verb.clone(),
            None => {
                let verb = tokens.remove(0);
                if tokens == ["("] {
                    block = Some(verb);
                    continue;
                }
                verb
            }
        };
        let arguments: Vec<&str> = tokens.iter().map(String::as_str).collect();
        match (verb.as_str(), arguments.as_slice()) {
            ("module", [path]) => gomod.module = Some((*path).to_owned()),
            ("go", [version]) => gomod.go = Some((*version).to_owned()),
            ("toolchain", [name]) => gomod.toolchain = Some((*name).to_owned()),
            ("require", [path, version]) => gomod.requires.push(Require {
                path: (*path).to_owned(),
                version: (*version).to_owned(),
                indirect: indirect(comment.as_deref()),
                line,
            }),
            ("exclude", [path, version]) => gomod.excludes.push(format!("{path}@{version}")),
            ("tool", [package]) => gomod.tools.push((*package).to_owned()),
            ("replace", arguments) => {
                let Some(arrow) = arguments.iter().position(|token| *token == "=>") else {
                    bail!("line {line}: a replace without =>");
                };
                let (old, new) = (&arguments[..arrow], &arguments[arrow + 1..]);
                let (old, old_version) = match old {
                    [path] => (path, None),
                    [path, version] => (path, Some((*version).to_owned())),
                    _ => bail!("line {line}: expected `replace module [version] => …`"),
                };
                let (new, new_version) = match new {
                    [path] => (path, None),
                    [path, version] => (path, Some((*version).to_owned())),
                    _ => bail!("line {line}: expected `replace … => module version` or `=> directory`"),
                };
                gomod.replaces.push(Replace {
                    old: (*old).to_owned(),
                    old_version,
                    new: (*new).to_owned(),
                    new_version,
                    line,
                });
            }
            // Retractions, godebug settings and ignored directories describe the module to others, not what it uses.
            ("retract" | "godebug" | "ignore", _) => {}
            ("module" | "go" | "toolchain" | "require" | "exclude" | "tool", _) => {
                bail!("line {line}: malformed {verb} directive")
            }
            // A directive a newer go command adds: not part of the graph.
            _ => {}
        }
    }
    if let Some(verb) = block {
        bail!("{verb} block is never closed");
    }
    Ok(gomod)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_directives_alone_and_in_blocks() {
        let gomod = parse(
            r#"// Command tool.
module "example.com/tool" // Deprecated: use v2

go 1.24
toolchain go1.24.2

require github.com/spf13/cobra v1.9.1

require (
	golang.org/x/sys v0.33.0 // indirect
	`example.com/quoted` v0.1.0 // indirect; for tests
	example.com/kept v1.0.0 // not indirect
)

replace example.com/kept v1.0.0 => ../kept
replace (
	golang.org/x/sys => golang.org/x/sys v0.34.0
)

exclude golang.org/x/net v0.1.0
retract [v1.0.0, v1.0.5]
retract (
	v0.9.0 // broken
)
tool golang.org/x/tools/cmd/stringer
"#,
        )
        .unwrap();
        assert_eq!(gomod.module.as_deref(), Some("example.com/tool"));
        assert_eq!(gomod.go.as_deref(), Some("1.24"));
        assert_eq!(gomod.toolchain.as_deref(), Some("go1.24.2"));
        let requires: Vec<(&str, &str, bool)> = gomod
            .requires
            .iter()
            .map(|r| (r.path.as_str(), r.version.as_str(), r.indirect))
            .collect();
        assert_eq!(
            requires,
            [
                ("github.com/spf13/cobra", "v1.9.1", false),
                ("golang.org/x/sys", "v0.33.0", true),
                ("example.com/quoted", "v0.1.0", true),
                ("example.com/kept", "v1.0.0", false),
            ]
        );
        assert_eq!(gomod.replaces[0].new, "../kept");
        assert_eq!(gomod.replaces[0].old_version.as_deref(), Some("v1.0.0"));
        assert_eq!(gomod.replaces[1].new_version.as_deref(), Some("v0.34.0"));
        assert_eq!(gomod.excludes, ["golang.org/x/net@v0.1.0"]);
        assert_eq!(gomod.tools, ["golang.org/x/tools/cmd/stringer"]);
    }

    #[test]
    fn a_malformed_requirement_or_an_open_block_is_an_error() {
        assert!(
            parse("module m\nrequire example.com/a\n")
                .unwrap_err()
                .to_string()
                .contains("line 2")
        );
        assert!(parse("module m\nrequire (\n\texample.com/a v1.0.0\n").is_err());
    }
}
