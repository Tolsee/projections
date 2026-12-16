//! The core of the `php-public-api` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: a PHP package's public API, read statically.
//!
//! Finds the package's sources from its `composer.json` `autoload` ([`composer`]), splits each into tokens and reads
//! its declarations without running PHP, and writes the public ones as `api/v0`. No PHP is needed and no code of the
//! examined repository runs.
//!
//! The built-in is [`defaults`], a composition of named passes over an [`Api`]: [`PASS_MANIFEST`] reads the inputs,
//! `composer.json` and the sources it autoloads, [`PASS_PARSE`] reads each source's declarations ([`Declaration`]),
//! and [`PASS_DECLARATIONS`] writes the public ones. A team's conventions are passes of its own between them: a
//! declaration's doc comment tags and attributes are in its [`Declared`], and [`Api::retain`] leaves out the ones a
//! team's markers say aren't API. [`main`] runs a composition as an extractor.

pub mod composer;
pub mod constants;
mod emit;
mod lex;
mod parse;
mod passes;
mod print;

pub use parse::{
    Callable, Case, ClassKind, ClassLike, Constant, Declaration, Declared, Doc, Function, Item, Member, Method, Modifiers,
    NamespaceConstant, Parameter, Property, Visibility,
};
pub use passes::{PASS_DECLARATIONS, PASS_MANIFEST, PASS_PARSE, Pass, Passes, defaults};

use anyhow::{Context as _, Result, ensure};
use constants::*;
use projections_extractor_sdk::{Context, Diagnostic, extraction, repository_path, strings};
use serde_json::{Map, Value, json};
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "php-public-api";

/// One source file's declarations, as [`PASS_PARSE`] reads them.
#[derive(Clone, Debug)]
pub struct Parsed {
    /// The file, relative to the project.
    pub path: String,
    /// Its declarations, in source order, each with the namespace it is in.
    pub declarations: Vec<Declaration>,
}

/// What the passes read and build: the package's manifest and sources, their declarations, then the API.
pub struct Api<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The package's directory, relative to the repository (`inputs.root`), by [`PASS_MANIFEST`]; empty for its root.
    pub root: String,
    /// The namespaces `inputs.namespaces` scopes the API to, by [`PASS_MANIFEST`]; empty for every namespace.
    pub namespaces: Vec<String>,
    /// Whether the revision lacks `composer.json` (before the package was added): later passes do nothing, and the
    /// extraction is absent.
    pub absent: bool,
    /// The parsed `composer.json`, by [`PASS_MANIFEST`].
    pub manifest: Value,
    /// The PHP files the package autoloads, in path order, by [`PASS_MANIFEST`].
    pub sources: Vec<composer::Source>,
    /// Each readable source's declarations, by [`PASS_PARSE`].
    pub parsed: Vec<Parsed>,
    /// The sources that can't be read, each `{source, line, reason}`, by [`PASS_PARSE`].
    pub unresolved: Vec<Value>,
    /// The public declarations and the `contains` relationships between them, by [`PASS_DECLARATIONS`].
    pub entities: Vec<Value>,
    pub relationships: Vec<Value>,
    /// The extraction's metadata, by [`PASS_DECLARATIONS`].
    pub metadata: Map<String, Value>,
}

impl<'c> Api<'c> {
    /// Nothing read yet, for `cx`.
    pub fn new(cx: &'c Context) -> Self {
        Api {
            cx,
            root: String::new(),
            namespaces: Vec::new(),
            absent: false,
            manifest: Value::Null,
            sources: Vec::new(),
            parsed: Vec::new(),
            unresolved: Vec::new(),
            entities: Vec::new(),
            relationships: Vec::new(),
            metadata: Map::new(),
        }
    }

    /// [`PASS_MANIFEST`]: reads `inputs.root` and `inputs.namespaces`, `composer.json` and the sources its `autoload`
    /// names. A manifest without an `autoload` fails: there is no API to read.
    pub fn read_manifest(&mut self) -> Result<()> {
        let cx = self.cx;
        let inputs = &cx.definition()["inputs"];
        self.root = match inputs.get("root") {
            Some(value) => repository_path(projections_extractor_sdk::text(value, "inputs.root")?)
                .context("inputs.root must be a directory relative to the project")?,
            None => String::new(),
        };
        self.namespaces = match inputs.get("namespaces") {
            Some(value) => strings(value, "inputs.namespaces")?,
            None => Vec::new(),
        };
        for namespace in &self.namespaces {
            ensure!(
                !namespace.trim_matches('\\').is_empty() && namespace.trim_matches('\\').split('\\').all(is_identifier),
                "inputs.namespaces names PHP namespaces such as `Acme\\Ledger`, not {namespace:?}"
            );
        }
        let manifest_path = composer::join(&self.root, COMPOSER_JSON);
        // The manifest is the subject: a revision without it (before the package was added) has no API.
        if !cx.subject_exists(&manifest_path)? {
            self.absent = true;
            return Ok(());
        }
        self.manifest = composer::manifest(&cx.read_source(&manifest_path)?).with_context(|| format!("Cannot read {manifest_path}"))?;
        let files = cx.files()?;
        self.sources = composer::sources(&self.manifest, &self.root, files);
        ensure!(
            !composer::autoload(&self.manifest, "autoload").is_empty(),
            "{manifest_path} has no autoload (psr-4, psr-0, classmap or files) naming the package's sources, so there is no API to read"
        );
        Ok(())
    }

    /// [`PASS_PARSE`]: reads each source's declarations. A source that can't be read or parsed is left out with a
    /// warning, and listed in `metadata.unresolved`.
    pub fn parse(&mut self) -> Result<()> {
        if self.absent {
            return Ok(());
        }
        let cx = self.cx;
        for source in &self.sources {
            // PHP reads source as bytes: text that isn't UTF-8, in a comment or a string, doesn't stop it.
            let read = cx.read_bytes(&source.path, MAX_SOURCE_BYTES);
            let text = read.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            match text.and_then(|text| parse::declarations(&lex::tokens(&text)?)) {
                Ok(declarations) => self.parsed.push(Parsed {
                    path: source.path.clone(),
                    declarations,
                }),
                Err(error) => {
                    let message = error.to_string();
                    let line = message
                        .strip_prefix("line ")
                        .and_then(|rest| rest.split(':').next())
                        .and_then(|line| line.parse::<u64>().ok());
                    let reason = message.split_once(": ").map_or(message.as_str(), |(_, reason)| reason).to_owned();
                    cx.warn(
                        Diagnostic::new(format!("{} can't be read, so its declarations are left out: {reason}", source.path))
                            .at(&source.path, line),
                    );
                    self.unresolved.push(json!({"source": source.path, "line": line, "reason": reason}));
                }
            }
        }
        Ok(())
    }

    /// Keeps the declarations `keep` accepts: each namespace's classes, functions and constants, and each class's
    /// members, by what they declare (their name, line, doc comment tags and attributes). A class left out takes its
    /// members with it.
    pub fn retain(&mut self, keep: impl Fn(&Declared) -> bool) {
        for parsed in &mut self.parsed {
            parsed.declarations.retain(|declaration| keep(declared(&declaration.item)));
            for declaration in &mut parsed.declarations {
                if let Item::Class(class) = &mut declaration.item {
                    class.members.retain(|member| keep(member_declared(member)));
                }
            }
        }
    }

    /// [`PASS_DECLARATIONS`]: writes the public declarations of the namespaces read, the protected members of the
    /// classes that can be extended, as `api/v0`, leaving out `@internal` ones. A declaration declared again is
    /// warned of; the first, by path, is shown.
    pub fn declare(&mut self) -> Result<()> {
        if self.absent {
            return Ok(());
        }
        let mut api = emit::Api::default();
        for parsed in &self.parsed {
            api.declarations(&parsed.path, &parsed.declarations, &self.namespaces);
        }
        for (path, line, id) in &api.duplicates {
            let message = format!("{id} is declared again; the first declaration, by path, is shown");
            self.cx.warn(Diagnostic::new(message).at(path, Some(*line as u64)));
        }
        let (entities, relationships) = api.build();
        let roots = composer::source_roots(&self.manifest, &self.root);
        let mut metadata = json!({
            "ecosystem": ECOSYSTEM,
            "analysis": ANALYSIS,
            "sources": roots,
            "files": self.sources.len(),
        });
        if let Some(name) = self.manifest["name"].as_str() {
            metadata["package"] = json!(name);
        }
        if !self.unresolved.is_empty() {
            metadata["unresolved"] = json!(self.unresolved);
        }
        self.entities = entities;
        self.relationships = relationships;
        self.metadata = metadata.as_object().cloned().unwrap_or_default();
        Ok(())
    }

    /// The extraction: absent for a revision without the package, else its public API.
    pub fn extraction(self) -> Value {
        if self.absent {
            return extraction(SCHEMA, vec![], vec![], Some(json!({"ecosystem": ECOSYSTEM})));
        }
        let mut extraction = extraction(SCHEMA, self.entities, self.relationships, Some(Value::Object(self.metadata)));
        extraction["presence"] = json!("present");
        extraction
    }
}

/// What a namespace item declares.
fn declared(item: &Item) -> &Declared {
    match item {
        Item::Class(class) => &class.declared,
        Item::Function(function) => &function.declared,
        Item::Constant(constant) => &constant.declared,
    }
}

/// What a class member declares.
fn member_declared(member: &Member) -> &Declared {
    match member {
        Member::Method(method) => &method.declared,
        Member::Property(property) => &property.declared,
        Member::Constant(constant) => &constant.declared,
        Member::Case(case) => &case.declared,
    }
}

/// The extraction `passes` build from the revision `cx` examines.
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut api = Api::new(cx);
    for pass in &passes.0 {
        pass.run(&mut api)?;
    }
    Ok(api.extraction())
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}

/// Whether `name` is a PHP identifier: a letter or underscore, then letters, digits and underscores.
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests;
