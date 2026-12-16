//! A `Gemfile.lock` (or `gems.locked`) as Bundler writes it: its sources with
//! the gems each one locks, what each gem depends on, and the dependencies the
//! Gemfile declares.

use anyhow::{Result, bail};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// A gem server (`GEM`), rubygems.org or a private one.
    Gem,
    /// A Git repository (`GIT`).
    Git,
    /// A directory (`PATH`), the project's own gemspec or another local gem.
    Path,
    /// A source a Bundler plugin provides (`PLUGIN SOURCE`).
    Plugin,
}

#[derive(Debug)]
pub struct Source {
    /// Its section: `GEM`, `GIT`, `PATH` or `PLUGIN SOURCE`.
    pub kind: SourceKind,
    /// Its `remote:` lines: a gem server's URL, a repository's or a directory.
    pub remotes: Vec<String>,
    /// Its other options: `revision`, `branch`, `tag`, `ref`, `glob`, `submodules`, a plugin's `type`.
    pub options: BTreeMap<String, String>,
}

/// One gem a dependency names, with the requirement it names it with (`~> 7.1, >= 7.1.3`).
#[derive(Clone, Debug)]
pub struct Requirement {
    /// The gem it names.
    pub name: String,
    /// What it requires of the gem's version, as written; none when it names none.
    pub constraint: Option<String>,
    /// Its line in the lockfile, 1-based.
    pub line: usize,
}

/// One locked gem: one line under a source's `specs:`. A gem locked for several
/// platforms has one spec per platform (`nokogiri (1.16.5-x86_64-linux)`).
#[derive(Debug)]
pub struct Spec {
    /// The gem's name.
    pub name: String,
    /// Its locked version, without the platform.
    pub version: String,
    /// The platform after the version, if any; `None` is the `ruby` platform.
    pub platform: Option<String>,
    /// Index into [`Lockfile::sources`].
    pub source: usize,
    /// The gems it depends on, as the lines under it name them.
    pub dependencies: Vec<Requirement>,
    /// Its line in the lockfile, 1-based.
    pub line: usize,
}

/// A whole lockfile, in the order Bundler writes it.
#[derive(Debug, Default)]
pub struct Lockfile {
    /// Its sources, in order; a [`Spec`] names its own by index.
    pub sources: Vec<Source>,
    /// Every locked gem of every source, in order.
    pub specs: Vec<Spec>,
    /// `DEPENDENCIES`: what the Gemfile declares.
    pub dependencies: Vec<Requirement>,
    /// `PLATFORMS`.
    pub platforms: Vec<String>,
    /// `RUBY VERSION`, without the leading `ruby `.
    pub ruby: Option<String>,
    /// `BUNDLED WITH`.
    pub bundler: Option<String>,
}

enum Section {
    None,
    Source(usize),
    Platforms,
    Dependencies,
    Ruby,
    Bundled,
    /// `CHECKSUMS` and anything newer Bundler adds: not part of the graph.
    Other,
}

/// `name`, `name (requirement)` or `name (version-platform)`, with Bundler's
/// trailing `!` for a declared dependency pinned to a source of its own.
fn name_and_parenthesized(text: &str) -> Result<(String, Option<String>)> {
    let text = text.strip_suffix('!').unwrap_or(text);
    match text.split_once(" (") {
        Some((name, rest)) => {
            let Some(inner) = rest.strip_suffix(')') else {
                bail!("expected `name (…)`, found `{text}`");
            };
            Ok((name.to_owned(), Some(inner.trim().to_owned()).filter(|inner| !inner.is_empty())))
        }
        None if !text.contains(' ') && !text.is_empty() => Ok((text.to_owned(), None)),
        None => bail!("expected a gem name, found `{text}`"),
    }
}

/// Reads a lockfile's text, as `Bundler::LockfileParser` does. An unresolved merge conflict, a gem without a version or
/// a line outside any section fails, with its line.
pub fn parse(text: &str) -> Result<Lockfile> {
    let mut lockfile = Lockfile::default();
    let mut section = Section::None;
    let mut in_specs = false;
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let raw = raw.trim_end_matches('\r');
        if raw.starts_with("<<<<<<<") || raw.starts_with(">>>>>>>") || raw.starts_with("=======") {
            bail!("line {line}: unresolved merge conflict");
        }
        if raw.trim().is_empty() {
            continue;
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        let content = raw.trim();
        if indent == 0 {
            in_specs = false;
            section = match content {
                "GEM" | "GIT" | "PATH" | "PLUGIN SOURCE" => {
                    let kind = match content {
                        "GEM" => SourceKind::Gem,
                        "GIT" => SourceKind::Git,
                        "PATH" => SourceKind::Path,
                        _ => SourceKind::Plugin,
                    };
                    lockfile.sources.push(Source {
                        kind,
                        remotes: vec![],
                        options: BTreeMap::new(),
                    });
                    Section::Source(lockfile.sources.len() - 1)
                }
                "PLATFORMS" => Section::Platforms,
                "DEPENDENCIES" => Section::Dependencies,
                "RUBY VERSION" => Section::Ruby,
                "BUNDLED WITH" => Section::Bundled,
                _ => Section::Other,
            };
            continue;
        }
        match section {
            Section::Source(source) => match indent {
                2 if content == "specs:" => in_specs = true,
                2 => {
                    let Some((key, value)) = content.split_once(':') else {
                        bail!("line {line}: expected `key: value` in a source, found `{content}`");
                    };
                    let value = value.trim().to_owned();
                    if key == "remote" {
                        lockfile.sources[source].remotes.push(value);
                    } else {
                        lockfile.sources[source].options.insert(key.to_owned(), value);
                    }
                }
                4 if in_specs => {
                    let (name, version) = name_and_parenthesized(content).map_err(|e| anyhow::anyhow!("line {line}: {e}"))?;
                    let Some(version) = version else {
                        bail!("line {line}: the locked gem {name} has no version");
                    };
                    // Bundler's own split: the version runs to the first `-`, the platform follows it.
                    let (version, platform) = match version.split_once('-') {
                        Some((version, platform)) => (version.to_owned(), Some(platform.to_owned())),
                        None => (version, None),
                    };
                    lockfile.specs.push(Spec {
                        name,
                        version,
                        platform,
                        source,
                        dependencies: vec![],
                        line,
                    });
                }
                6 if in_specs => {
                    let Some(spec) = lockfile.specs.last_mut().filter(|spec| spec.source == source) else {
                        bail!("line {line}: a dependency outside a locked gem");
                    };
                    let (name, constraint) = name_and_parenthesized(content).map_err(|e| anyhow::anyhow!("line {line}: {e}"))?;
                    spec.dependencies.push(Requirement { name, constraint, line });
                }
                _ => bail!("line {line}: unexpected indentation in a source"),
            },
            Section::Platforms => lockfile.platforms.push(content.to_owned()),
            Section::Dependencies => {
                let (name, constraint) = name_and_parenthesized(content).map_err(|e| anyhow::anyhow!("line {line}: {e}"))?;
                lockfile.dependencies.push(Requirement { name, constraint, line });
            }
            Section::Ruby => lockfile.ruby = Some(content.strip_prefix("ruby ").unwrap_or(content).to_owned()),
            Section::Bundled => lockfile.bundler = Some(content.to_owned()),
            Section::None => bail!("line {line}: expected a section such as GEM or DEPENDENCIES"),
            Section::Other => {}
        }
    }
    Ok(lockfile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sources_specs_platform_variants_and_declarations() {
        let lockfile = parse(
            r"GIT
  remote: https://github.com/rails/rails.git
  revision: 0123abc
  branch: main
  specs:
    rails (8.1.0.alpha)
      actionpack (= 8.1.0.alpha)

GEM
  remote: https://rubygems.org/
  specs:
    nokogiri (1.16.5-x86_64-linux)
      racc (~> 1.4)
    racc (1.8.1)

PLATFORMS
  x86_64-linux

DEPENDENCIES
  nokogiri (>= 1.16, < 2)
  rails!

RUBY VERSION
   ruby 3.3.4p94

BUNDLED WITH
   2.5.16
",
        )
        .unwrap();
        assert_eq!(lockfile.sources.len(), 2);
        assert_eq!(lockfile.sources[0].kind, SourceKind::Git);
        assert_eq!(lockfile.sources[0].options["revision"], "0123abc");
        assert_eq!(lockfile.specs[1].name, "nokogiri");
        assert_eq!(lockfile.specs[1].version, "1.16.5");
        assert_eq!(lockfile.specs[1].platform.as_deref(), Some("x86_64-linux"));
        assert_eq!(lockfile.specs[1].dependencies[0].constraint.as_deref(), Some("~> 1.4"));
        assert_eq!(lockfile.dependencies[0].constraint.as_deref(), Some(">= 1.16, < 2"));
        assert_eq!(lockfile.dependencies[1].name, "rails");
        assert_eq!(lockfile.ruby.as_deref(), Some("3.3.4p94"));
        assert_eq!(lockfile.bundler.as_deref(), Some("2.5.16"));
    }

    #[test]
    fn a_merge_conflict_is_an_error_not_a_graph() {
        let error = parse("GEM\n  remote: https://rubygems.org/\n  specs:\n<<<<<<< HEAD\n    rack (3.1.7)\n").unwrap_err();
        assert!(error.to_string().contains("merge conflict"), "{error}");
    }
}
