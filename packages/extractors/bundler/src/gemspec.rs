//! A gem's `*.gemspec`, read statically: the literal calls a `Gem::Specification.new` block makes, with no Ruby.
//! What a gem library declares when it tracks no lockfile: the contract its users install against.

use crate::{Graph, ROOT, object};
use projections_extractor_sdk::{Context, key, parent};
use serde_json::json;

/// The relationship kind of a development dependency, which the `dependencies` renderer names as one.
const DEVELOPMENT: &str = "devDependencies";
/// The relationship kind of a runtime dependency, as the lockfile's.
const RUNTIME: &str = "depends-on";

/// A requirement a gemspec declares: a dependency, or the Ruby version.
#[derive(Debug, PartialEq)]
pub struct Declared {
    /// The gem it names.
    pub name: String,
    /// Its requirements, joined with `, ` as Bundler writes them (`>= 1.0, < 2`); none when it declares none.
    pub requirement: Option<String>,
    /// `add_development_dependency`: needed to develop the gem, not to use it.
    pub development: bool,
    pub line: usize,
}

/// What a gemspec declares, as far as its literal calls say.
#[derive(Debug, Default)]
pub struct Gemspec {
    /// `name`, when a string literal.
    pub name: Option<String>,
    /// `version`, when a string literal (most gems name a constant: `Sidekiq::VERSION`).
    pub version: Option<String>,
    /// `required_ruby_version`, when literal (`">= 3.2.0"`, `[">= 3.2", "< 4"]`, `Gem::Requirement.new(…)`).
    pub ruby: Option<String>,
    /// The dependencies its literal calls declare, in order.
    pub dependencies: Vec<Declared>,
    /// Calls whose arguments aren't literals, `(line, text)`: what reading the source can't say.
    pub unresolved: Vec<(usize, String)>,
}

/// The `add_*dependency` methods, and whether each declares a development dependency.
const DEPENDENCY_METHODS: [(&str, bool); 3] = [
    ("add_development_dependency", true),
    ("add_runtime_dependency", false),
    ("add_dependency", false),
];

/// The attributes read from an assignment (`s.name = "sidekiq"`).
const ATTRIBUTES: [&str; 3] = ["name", "version", "required_ruby_version"];

/// The delimiters `%q` and `%Q` strings may use, by their opening character.
const PERCENT_DELIMITERS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

/// Reads a gemspec's literal calls, without Ruby. A call it can't read is listed in [`Gemspec::unresolved`], never an
/// error.
pub fn parse(source: &str) -> Gemspec {
    let mut gemspec = Gemspec::default();
    let lines: Vec<&str> = source.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let line = index + 1;
        let (statement, next) = statement(&lines, index);
        index = next;
        let code = statement.as_str();
        if let Some((method, rest)) = call(code) {
            let development = DEPENDENCY_METHODS
                .iter()
                .find(|(name, _)| *name == method)
                .is_some_and(|(_, development)| *development);
            match arguments(rest) {
                Some(values) if !values.is_empty() => {
                    let requirement = (values.len() > 1).then(|| values[1..].join(", "));
                    gemspec.dependencies.push(Declared {
                        name: values[0].clone(),
                        requirement,
                        development,
                        line,
                    });
                }
                _ => gemspec.unresolved.push((line, code.to_owned())),
            }
            continue;
        }
        if let Some((attribute, value)) = assignment(code) {
            let literal = requirement_value(value);
            match (attribute, literal) {
                ("name", Some(value)) => gemspec.name = Some(value),
                ("version", Some(value)) => gemspec.version = Some(value),
                ("required_ruby_version", Some(value)) => gemspec.ruby = Some(value),
                // A version named by a constant is usual, and says nothing about dependencies.
                ("version", None) => {}
                _ => gemspec.unresolved.push((line, code.to_owned())),
            }
        }
    }
    gemspec
}

/// The statement starting at line `index` (0-based) of `lines`, comments removed, continued onto the lines after it
/// while it ends with a comma or an operator or has a parenthesis or bracket open; and the index after it.
fn statement(lines: &[&str], index: usize) -> (String, usize) {
    let mut text = strip_comment(lines[index]).trim().to_owned();
    let mut next = index + 1;
    while next < lines.len() && continues(&text) {
        text.push(' ');
        text.push_str(strip_comment(lines[next]).trim());
        next += 1;
    }
    (text, next)
}

/// Whether Ruby code goes on past its line: it ends with `,`, `\\` or an operator, or opens more brackets than it
/// closes.
fn continues(code: &str) -> bool {
    let open = code.matches(['(', '[']).count();
    let close = code.matches([')', ']']).count();
    open > close || code.ends_with([',', '\\', '+', '('])
}

/// The line without its comment: from a `#` outside a string.
fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, character) in line.char_indices() {
        match quote {
            Some(open) => {
                if escaped {
                    escaped = false;
                } else if character == '\\' {
                    escaped = true;
                } else if character == open {
                    quote = None;
                }
            }
            None if character == '"' || character == '\'' => quote = Some(character),
            None if character == '#' => return &line[..at],
            None => {}
        }
    }
    line
}

/// A dependency call (`s.add_dependency "rack", ">= 3"`): its method, and the text after it.
fn call(code: &str) -> Option<(&'static str, &str)> {
    let (_, after) = code.split_once('.')?;
    let after = after.trim_start();
    DEPENDENCY_METHODS.iter().find_map(|(method, _)| {
        let rest = after.strip_prefix(method)?;
        rest.starts_with(|character: char| character == '(' || character.is_whitespace())
            .then_some((*method, rest))
    })
}

/// An attribute assignment (`spec.required_ruby_version = ">= 3.2"`): the attribute and its value's text.
fn assignment(code: &str) -> Option<(&'static str, &str)> {
    let (_, after) = code.split_once('.')?;
    let (attribute, value) = after.split_once('=')?;
    if value.starts_with('=') || value.starts_with('~') {
        return None;
    }
    let attribute = ATTRIBUTES.iter().find(|name| **name == attribute.trim())?;
    Some((attribute, value.trim()))
}

/// A requirement's value: a string, an array of strings, or `Gem::Requirement.new(…)` of them, joined with `, `.
fn requirement_value(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(".freeze");
    let inner = text
        .strip_prefix("Gem::Requirement.new")
        .map(|rest| {
            rest.trim()
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or(rest)
        })
        .unwrap_or(text);
    let values = arguments(inner)?;
    (!values.is_empty()).then(|| values.join(", "))
}

/// A call's arguments, each a string literal or an array of them (flattened), with or without parentheses; `None`
/// when any isn't a literal.
fn arguments(text: &str) -> Option<Vec<String>> {
    let mut text = text.trim();
    if let Some(inner) = text.strip_prefix('(') {
        text = inner.trim_end().strip_suffix(')')?;
    }
    let mut values = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        if let Some(array) = rest.strip_prefix('[') {
            let (inner, after) = array.split_once(']')?;
            values.extend(arguments(inner)?);
            rest = after.strip_prefix(".freeze").unwrap_or(after).trim_start();
        } else {
            let (value, after) = string(rest)?;
            values.push(value);
            rest = after.strip_prefix(".freeze").unwrap_or(after).trim_start();
        }
        rest = match rest.strip_prefix(',') {
            Some(after) => after.trim_start(),
            None if rest.is_empty() => rest,
            None => return None,
        };
    }
    Some(values)
}

/// A string literal at the start of `text` (`"rack"`, `'rack'`, `%q<rack>`), and the text after it; `None` for
/// anything else, an interpolated string included.
fn string(text: &str) -> Option<(String, &str)> {
    let (close, body_start) = match text.chars().next()? {
        quote @ ('"' | '\'') => (quote, 1),
        '%' => {
            let mut chars = text.chars().skip(1);
            let kind = chars.next()?;
            if kind != 'q' && kind != 'Q' {
                return None;
            }
            let open = chars.next()?;
            let close = PERCENT_DELIMITERS
                .iter()
                .find(|(start, _)| *start == open)
                .map_or(open, |(_, end)| *end);
            (close, 3)
        }
        _ => return None,
    };
    let body = &text[body_start..];
    let end = body.find(close)?;
    let value = &body[..end];
    if value.contains("#{") || value.contains('\\') {
        return None;
    }
    Some((value.to_owned(), &body[end + close.len_utf8()..]))
}

/// The one `*.gemspec` beside the lockfile `path`: none when there is none, and an error naming them when there are
/// several, for `inputs.gemspec` to choose.
pub fn beside(cx: &Context, path: &str) -> anyhow::Result<Option<String>> {
    let directory = parent(path);
    let found: Vec<&String> = cx
        .files()?
        .iter()
        .filter(|file| parent(file) == directory && file.ends_with(".gemspec"))
        .collect();
    match found.as_slice() {
        [] => Ok(None),
        [only] => Ok(Some((*only).clone())),
        several => anyhow::bail!(
            "{path} isn't tracked and {} gemspecs are beside it ({}); name one with inputs.gemspec",
            several.len(),
            several.iter().map(|file| file.as_str()).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// A gemspec's declarations as the dependency graph: the gemspec is the project (with `required_ruby_version` as its
/// `ruby`), with an edge carrying its requirement to each gem it declares (`devDependencies` for a development one).
/// Gems have no versions and no dependencies of their own: nothing resolves them.
pub fn graph(gemspec: &Gemspec, path: &str) -> Graph {
    let evidence = |line: usize| json!([{"kind": "gemspec", "source": path, "location": {"line": line}}]);
    let mut root = json!({"path": parent(path), "gemspec": path});
    if let Some(name) = &gemspec.name {
        root["name"] = json!(name);
    }
    if let Some(version) = &gemspec.version {
        root["version"] = json!(version);
    }
    if let Some(ruby) = &gemspec.ruby {
        root["ruby"] = json!(ruby);
    }
    let label = path.rsplit('/').next().unwrap_or(path);
    let mut entities = vec![json!({
        "id": ROOT, "kind": "project", "label": label, "data": root, "confidence": "authoritative",
        "evidence": [{"kind": "gemspec", "source": path}]
    })];
    let mut relationships = std::collections::BTreeMap::new();
    for declared in &gemspec.dependencies {
        let id = key(&["package", &declared.name]);
        if !entities.iter().any(|entity| entity["id"] == id.as_str()) {
            entities.push(json!({"id": id, "kind": "package", "label": declared.name, "data": {}, "confidence": "authoritative", "evidence": evidence(declared.line)}));
        }
        let kind = if declared.development { DEVELOPMENT } else { RUNTIME };
        let relationship_id = key(&[kind, ROOT, &id]);
        let mut relationship = json!({"id": relationship_id, "kind": kind, "from": ROOT, "to": id, "data": {}, "confidence": "authoritative", "evidence": evidence(declared.line)});
        if let Some(requirement) = &declared.requirement {
            relationship["label"] = json!(requirement);
            relationship["data"]["version"] = json!(requirement);
        }
        relationships.entry(relationship_id).or_insert(relationship);
    }
    entities.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let unresolved: Vec<String> = gemspec
        .unresolved
        .iter()
        .map(|(line, text)| format!("{path}:{line}: {text}"))
        .collect();
    let limitations = [
        "No lockfile is tracked, so this is the gemspec's declarations: each gem with the requirement it declares, no version and no dependencies of its own.",
        "The gemspec, Ruby code, is read without running it: only literal add_dependency, add_runtime_dependency and add_development_dependency calls and name, version and required_ruby_version assignments; a call with a computed argument is listed in metadata.unresolved.",
    ];
    Graph {
        entities,
        relationships: relationships.into_values().collect(),
        metadata: object(json!({"gemspec": path, "unresolved": unresolved, "limitations": limitations})),
        gems: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_calls_are_read_and_computed_ones_listed() {
        let gemspec = parse(
            r#"require_relative "lib/sidekiq/version"

Gem::Specification.new do |gem|
  gem.name = "sidekiq" # the gem
  gem.version = Sidekiq::VERSION
  gem.required_ruby_version = ">= 3.2.0"
  gem.add_dependency "redis-client", ">= 0.29.0"
  gem.add_runtime_dependency("rack", ">= 3.2.0", "< 4")
  gem.add_dependency %q<logger>
  gem.add_dependency 'json', ['>= 2.16', '< 3']
  gem.add_development_dependency "rake", "~> 13.0"
  gem.add_dependency "connection_pool", POOL_VERSION
end
"#,
        );
        assert_eq!(gemspec.name.as_deref(), Some("sidekiq"));
        assert_eq!(gemspec.version, None);
        assert_eq!(gemspec.ruby.as_deref(), Some(">= 3.2.0"));
        let declared: Vec<(&str, Option<&str>, bool)> = gemspec
            .dependencies
            .iter()
            .map(|item| (item.name.as_str(), item.requirement.as_deref(), item.development))
            .collect();
        assert_eq!(
            declared,
            [
                ("redis-client", Some(">= 0.29.0"), false),
                ("rack", Some(">= 3.2.0, < 4"), false),
                ("logger", None, false),
                ("json", Some(">= 2.16, < 3"), false),
                ("rake", Some("~> 13.0"), true),
            ]
        );
        assert_eq!(
            gemspec.unresolved,
            [(12, r#"gem.add_dependency "connection_pool", POOL_VERSION"#.to_owned())]
        );
    }

    #[test]
    fn a_call_continued_on_the_next_lines_is_one_call() {
        let gemspec = parse(
            "Gem::Specification.new do |s|\n  s.add_dependency \"rack\",\n    \">= 3\"\n  s.add_dependency \"json\",\n    JSON_VERSION\n  s.add_dependency(\n    \"logger\", [\">= 1\"].freeze\n  )\nend\n",
        );
        let declared: Vec<(&str, Option<&str>, usize)> = gemspec
            .dependencies
            .iter()
            .map(|item| (item.name.as_str(), item.requirement.as_deref(), item.line))
            .collect();
        assert_eq!(declared, [("rack", Some(">= 3"), 2), ("logger", Some(">= 1"), 6)]);
        assert_eq!(gemspec.unresolved, [(4, r#"s.add_dependency "json", JSON_VERSION"#.to_owned())]);
    }

    #[test]
    fn requirement_values_take_every_literal_form() {
        assert_eq!(
            requirement_value(r#"Gem::Requirement.new(">= 2.7", "< 4")"#).as_deref(),
            Some(">= 2.7, < 4")
        );
        assert_eq!(requirement_value(r#"[">= 2.7"]"#).as_deref(), Some(">= 2.7"));
        assert_eq!(requirement_value(r#"">= 3".freeze"#).as_deref(), Some(">= 3"));
        assert_eq!(requirement_value("RUBY_REQUIREMENT"), None);
        assert_eq!(requirement_value(r##""#{x}""##), None);
    }
}
