//! Resolving a module's exports as Rust does: its own items and named
//! imports, and its glob imports' items, from this crate or a dependency.

use super::builder::Builder;
use super::rustdoc::{inner, key, public};
use anyhow::Result;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Rust's namespaces, as bits: one name can name an item in each.
const TYPES: u8 = 1;
const VALUES: u8 = 2;
const MACROS: u8 = 4;

/// What one name a module exports refers to.
enum Target<'a> {
    /// Item `id` of document `document`.
    Item { document: usize, id: String },
    /// A named `use` of an item in no loaded document: the `use` item, of document `document`.
    ReExport { document: usize, item: &'a Value, source: String },
    /// A glob `use` of crate `name`, whose rustdoc JSON isn't loaded: the `use` item, of document `document`.
    Unexpanded {
        document: usize,
        item: &'a Value,
        source: String,
        name: String,
    },
}

/// A name a module exports, the namespaces it's in and what it refers to.
struct Export<'a> {
    name: String,
    namespaces: u8,
    target: Target<'a>,
}

impl Export<'_> {
    /// What two exports of one name must share to be the same item.
    fn identity(&self) -> String {
        match &self.target {
            Target::Item { document, id } => format!("{document}:{id}"),
            Target::ReExport { source, .. } | Target::Unexpanded { source, .. } => source.clone(),
        }
    }
}

/// Whether `Builder::declare` declares an item on its own: what a module can contain.
fn declarable(item: &Value) -> bool {
    matches!(
        inner(item),
        Some((
            "module" | "struct" | "union" | "enum" | "trait" | "function" | "constant" | "static" | "type_alias" | "macro" | "proc_macro",
            _
        ))
    )
}

/// The namespaces an item's name is in: a unit or tuple struct's is its constructor's too.
fn namespaces(item: &Value) -> u8 {
    match inner(item) {
        Some(("struct", value)) if value["kind"] == "unit" || value["kind"].get("tuple").is_some() => TYPES | VALUES,
        Some(("function" | "constant" | "static", _)) => VALUES,
        Some(("macro" | "proc_macro", _)) => MACROS,
        Some(("use", _)) => TYPES | VALUES | MACROS,
        _ => TYPES,
    }
}

impl<'a> Builder<'a> {
    pub(super) fn module(&mut self, module: &'a Value, parent: &str, path: &str) -> Result<()> {
        for export in self.exports(module, path, &mut BTreeSet::new())? {
            let name = export.name;
            match export.target {
                Target::Item { document, id } => {
                    // Another crate's item when the document differs, re-exported here by name or by a glob.
                    let crossing = document != self.current;
                    self.within(document, |builder| -> Result<()> {
                        let Some(item) = builder.item(&id) else {
                            return Ok(());
                        };
                        builder.declare(&id, item, &name, parent, path)?;
                        if crossing {
                            builder.re_exported_from(&id, &format!("rust:{path}::{name}"));
                        }
                        Ok(())
                    })?
                }
                // Emitted in the document whose `use` it is, so the entity's source is that document's item.
                Target::ReExport { document, item, source } => self.within(document, |builder| {
                    builder.re_export(&format!("rust:{path}::{name}"), parent, &name, &source, item)
                }),
                Target::Unexpanded {
                    document,
                    item,
                    source,
                    name,
                } => {
                    self.within(document, |builder| {
                        builder.re_export(&format!("rust:{path}::*"), parent, "*", &format!("{source}::*"), item)
                    });
                    self.limitations.insert(format!(
                        "`pub use {source}::*` in `{path}` is not expanded: no rustdoc JSON for crate `{name}`"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Each item of dependency `document` by the first public path its own
    /// crate exports it at, breadth first, with each module's exports resolved
    /// as Rust does (so a glob's item that a module's own name hides isn't
    /// exported there). Another crate's items are left out, and resolving them
    /// adds no limitations: they're another crate's own.
    pub(super) fn origins(&mut self, document: usize) -> Result<BTreeMap<String, String>> {
        let limitations = self.limitations.clone();
        let found = self.within(document, |builder| -> Result<BTreeMap<String, String>> {
            let (root, name) = (
                builder.documents[document].root.clone(),
                builder.documents[document].name.to_owned(),
            );
            let mut found = BTreeMap::from([(root.clone(), name.clone())]);
            let mut queue = VecDeque::from([(root, name)]);
            while let Some((module, path)) = queue.pop_front() {
                let Some(module) = builder.item(&module) else {
                    continue;
                };
                for export in builder.exports(module, &path, &mut BTreeSet::new())? {
                    let Target::Item { document: from, id } = export.target else {
                        continue;
                    };
                    if from != document || found.contains_key(&id) {
                        continue;
                    }
                    let full = format!("{path}::{}", export.name);
                    found.insert(id.clone(), full.clone());
                    if builder.item(&id).is_some_and(|item| matches!(inner(item), Some(("module", _)))) {
                        queue.push_back((id, full));
                    }
                }
            }
            Ok(found)
        });
        self.limitations = limitations;
        found
    }

    /// The names a module of the current document exports, as Rust resolves
    /// them: its public items and named imports, and its public glob imports'
    /// exports, less those its own names hide in the same namespace. A name two
    /// glob imports bring for different items is ambiguous, and exported by
    /// neither. `ancestors` are the glob-imported modules being resolved, which a
    /// cycle of glob imports returns to.
    fn exports(&mut self, module: &'a Value, path: &str, ancestors: &mut BTreeSet<String>) -> Result<Vec<Export<'a>>> {
        let Some(("module", inner)) = self::inner(module) else {
            return Ok(Vec::new());
        };
        // In source order, each glob import's exports where it is, so the first path to an item stays the same.
        let (mut order, mut globs, mut own) = (Vec::new(), Vec::new(), BTreeMap::<String, u8>::new());
        for child in inner["items"].as_array().into_iter().flatten() {
            let child = key(child)?;
            let Some(item) = self.item(&child) else {
                continue;
            };
            let export = match self::inner(item) {
                Some(("use", target)) if target["is_glob"] == true => {
                    if public(item) {
                        order.push(Err(globs.len()));
                        globs.push((item, target));
                    }
                    continue;
                }
                Some(("use", target)) => self.named(item, target),
                _ => match item["name"].as_str() {
                    Some(name) => Export {
                        name: name.to_owned(),
                        namespaces: namespaces(item),
                        target: Target::Item {
                            document: self.current,
                            id: child,
                        },
                    },
                    None => continue,
                },
            };
            // Private names hide glob imports too.
            *own.entry(export.name.clone()).or_default() |= export.namespaces;
            if public(item) {
                order.push(Ok(export));
            }
        }
        let mut imported = Vec::new();
        for (item, target) in globs {
            imported.push(self.glob(item, target, path, ancestors)?);
        }
        let mut candidates = BTreeMap::<&str, Vec<(u8, String)>>::new();
        for export in imported
            .iter()
            .flatten()
            .filter(|export| !matches!(export.target, Target::Unexpanded { .. }))
        {
            candidates
                .entry(&export.name)
                .or_default()
                .push((export.namespaces, export.identity()));
        }
        let mut chosen = BTreeMap::new();
        for (name, mut found) in candidates {
            let hidden = own.get(name).copied().unwrap_or(0);
            found.retain(|(namespaces, _)| namespaces & !hidden != 0);
            found.sort_by(|a, b| a.1.cmp(&b.1));
            found.dedup_by(|a, b| a.1 == b.1);
            match found.len() {
                0 => {}
                1 if hidden == 0 => {
                    chosen.insert(name.to_owned(), found.remove(0).1);
                }
                // Rust would export both, in different namespaces, but they'd share an ID.
                _ if hidden != 0 => {
                    self.limitations.insert(format!(
                        "`{path}::{name}` from a glob re-export is not shown: the module's own `{name}`, in another namespace, has its ID"
                    ));
                }
                _ => {
                    self.limitations.insert(format!(
                        "`{path}::{name}` is not shown: glob re-exports bring more than one item named `{name}`"
                    ));
                }
            }
        }
        let mut imported: Vec<_> = imported.into_iter().map(Some).collect();
        let mut exports = Vec::new();
        for entry in order {
            match entry {
                Ok(export) => exports.push(export),
                Err(glob) => {
                    for export in imported[glob].take().into_iter().flatten() {
                        let keep = match export.target {
                            Target::Unexpanded { .. } => true,
                            // An item two glob imports both bring is exported once, at the first.
                            _ => chosen.get(&export.name) == Some(&export.identity()) && chosen.remove(&export.name).is_some(),
                        };
                        if keep {
                            exports.push(export);
                        }
                    }
                }
            }
        }
        Ok(exports)
    }

    /// The exports of the module a public glob `use` imports, from this crate
    /// or a dependency whose rustdoc JSON is loaded; or, for another crate's
    /// module, that it isn't expanded.
    fn glob(&mut self, item: &'a Value, target: &Value, path: &str, ancestors: &mut BTreeSet<String>) -> Result<Vec<Export<'a>>> {
        let Ok(target_id) = key(&target["id"]) else {
            return Ok(Vec::new());
        };
        let (document, module_id) = match self.item(&target_id) {
            Some(_) => (self.current, target_id),
            None => match self.external(&target_id) {
                Ok(found) => found,
                Err(Some(name)) => {
                    let source = target["source"].as_str().unwrap_or(name).to_owned();
                    let name = name.to_owned();
                    return Ok(vec![Export {
                        name: "*".into(),
                        namespaces: 0,
                        target: Target::Unexpanded {
                            document: self.current,
                            item,
                            source,
                            name,
                        },
                    }]);
                }
                Err(None) => return Ok(Vec::new()),
            },
        };
        let scoped = format!("{document}:{module_id}");
        if !ancestors.insert(scoped.clone()) {
            return Ok(Vec::new());
        }
        let found = self.within(document, |builder| match builder.item(&module_id) {
            Some(module) => builder.exports(module, path, ancestors),
            None => Ok(Vec::new()),
        });
        ancestors.remove(&scoped);
        found
    }

    /// A named `use`: a local item, an item of a dependency whose rustdoc JSON
    /// is loaded, or else a re-export of another crate's item. An item only
    /// its parent declares, such as an enum's variant, is a re-export too.
    fn named(&self, item: &'a Value, target: &Value) -> Export<'a> {
        let name = target["name"].as_str().unwrap_or_default().to_owned();
        let target_id = key(&target["id"]).ok();
        if let Some(id) = target_id.as_deref()
            && let Some(target_item) = self.item(id)
            && target_item["crate_id"] == 0
            && declarable(target_item)
        {
            return Export {
                name,
                namespaces: namespaces(target_item),
                target: Target::Item {
                    document: self.current,
                    id: id.to_owned(),
                },
            };
        }
        if let Some((document, id)) = target_id.as_deref().and_then(|id| self.external(id).ok())
            && let Some(target_item) = self.documents[document].index.get(&id)
            && declarable(target_item)
        {
            return Export {
                name,
                namespaces: namespaces(target_item),
                target: Target::Item { document, id },
            };
        }
        let source = target["source"].as_str().unwrap_or(&name).to_owned();
        Export {
            name,
            namespaces: TYPES | VALUES | MACROS,
            target: Target::ReExport {
                document: self.current,
                item,
                source,
            },
        }
    }
}
