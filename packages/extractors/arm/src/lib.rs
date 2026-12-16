//! The core of the `azure-what-if` built-in, public so a team composes its own conventions on top of it rather than
//! fork it: the Azure resources a deployment leaves in its scope, from an Azure Resource Manager what-if result. Every
//! resource ARM predicts, with the change that gets it there, contained by its resource group and parent resource and
//! joined by the resource IDs in its properties. See `docs/models/infrastructure-model.md`.
//!
//! The model is ARM's own: [`parse_id`] reads a resource ID into a [`ResourceId`] (its type, names, resource group and
//! parent), [`Secrets`] says which properties hold secrets by their names, [`resource_ids`] finds the resource IDs in a
//! payload, and [`Expressions`] evaluates the literal template expressions Bicep emits in names and `dependsOn`.
//!
//! The built-in is [`defaults`], a composition of named passes over a [`Database`]: [`PASS_WHAT_IF`] reads the
//! what-if result and the compiled template (`inputs.whatIfJsonPath`, or `az` with trust), [`PASS_RESOURCES`] lists the
//! resources, [`PASS_CONTAINMENT`] puts each inside its container, [`PASS_REFERENCES`] joins them by the resource IDs
//! in their payloads and [`PASS_DEPENDENCIES`] adds the template's `dependsOn`. A team's conventions are passes of its
//! own: one before [`PASS_RESOURCES`] can teach [`Database::secrets`] the names it gives secrets; one after
//! [`PASS_REFERENCES`] can add the references its naming or tags imply. [`main`] runs a composition as an extractor.
//!
//! ```no_run
//! use projections_extractor_arm::{PASS_REFERENCES, Pass, defaults, lookup};
//!
//! fn main() -> std::process::ExitCode {
//!     // A resource's `keyVault` tag names the vault it reads its secrets from.
//!     let vaults = Pass::new("vaults", |database| {
//!         for (key, resource) in &database.resources {
//!             let Some(name) = resource.payload["tags"]["keyVault"].as_str() else { continue };
//!             if let Some(vault) = lookup(&database.resources, "Microsoft.KeyVault/vaults", name) {
//!                 let reference = database.references.entry((key.clone(), vault)).or_default();
//!                 reference.attributes.insert("tags.keyVault".into());
//!             }
//!         }
//!         Ok(())
//!     });
//!     projections_extractor_arm::main(defaults().after(PASS_REFERENCES, [vaults]))
//! }
//! ```

mod constants;
mod expressions;
mod graph;
mod native;
mod passes;
mod payload;
mod resource_id;

pub use constants::MAX_EXPRESSION_DEPTH;
pub use expressions::{Evaluated, Expressions};
pub use graph::{
    KIND_RESOURCE, KIND_RESOURCE_GROUP, Reference, References, Resource, Resources, action, contain, container, declared, listed, lookup,
    reference_edges, references, resolve, resource_entity, resource_group_entity, succeeded, template_dependencies,
};
pub use native::native;
pub use passes::{PASS_CONTAINMENT, PASS_DEPENDENCIES, PASS_REFERENCES, PASS_RESOURCES, PASS_WHAT_IF, Pass, Passes, defaults};
pub use payload::{
    BACK_REFERENCES, BOOKKEEPING, IDENTIFIER_SUFFIXES, KNOWN_AFTER_DEPLOYMENT, SECRET_WORDS, SENSITIVE, Secrets, remove_path, resource_ids,
    template_expression,
};
pub use resource_id::{ResourceId, ancestors, is_ancestor, parse_id};

use anyhow::{Result, bail};
use projections_extractor_sdk::{Context, input, object, read_json};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::ExitCode;

/// The built-in's name, which [`main`] reports its failures under.
pub const EXTRACTOR: &str = "azure-what-if";

/// The vocabulary every extraction declares, defined in `docs/models/infrastructure-model.md`.
pub const VOCABULARY: &str = "infrastructure/v0";

/// What the extraction always leaves out, listed in `metadata.limitations`.
pub const LIMITATIONS: [&str; 4] = [
    "References are resource IDs found in resource properties, attached to the nearest listed resource.",
    "ARM marks no values sensitive: properties whose names say they hold secrets are replaced, other secrets cannot be detected.",
    "Template expressions ARM cannot evaluate before deployment are shown as (known after deployment).",
    "ARM does not predict replacement; Deploy means ARM cannot tell whether properties change.",
];

/// What a revision without the declared what-if result or template describes: no changes.
static ABSENT: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| json!({"status": "Succeeded", "changes": []}));

/// What passes share: the revision they read, its what-if result and compiled template, the rules for reading
/// payloads, and the resources, entities, relationships, references and metadata they draw.
pub struct Database<'c> {
    /// The extractor's context: the revision's files and the definition's inputs.
    pub cx: &'c Context,
    /// The what-if result, by [`PASS_WHAT_IF`]: the CLI's or the REST response, or one without changes when the
    /// revision has neither the result nor the template.
    pub document: Value,
    /// The compiled template whose `dependsOn` adds dependencies, by [`PASS_WHAT_IF`], if there is one.
    pub template: Option<Value>,
    /// Which properties hold secrets, whose values [`PASS_RESOURCES`] replaces: the built-in's rule, unless a pass
    /// changes it.
    pub secrets: Secrets,
    /// The read-only properties pointing back at what uses a resource, which are neither its values nor references:
    /// [`BACK_REFERENCES`], unless a pass changes them. Each is a property path as [`resource_ids`] writes it
    /// (`settings.owner` for `properties.settings.owner.id`).
    pub back_references: Vec<String>,
    /// The resources the deployment leaves, by key, and the raw IDs of those it deletes, by [`PASS_RESOURCES`].
    pub resources: Resources,
    pub destroyed: Vec<String>,
    /// The extraction's entities by ID, by [`PASS_CONTAINMENT`]: each resource's, and each resource group's that
    /// contains them.
    pub entities: BTreeMap<String, Value>,
    /// The extraction's relationships besides the references: the `contains` edges, by [`PASS_CONTAINMENT`], and any a
    /// pass adds. A relationship's ID is kept once, the first time it is drawn.
    pub relationships: Vec<Value>,
    /// The references between resources, by [`PASS_REFERENCES`] and [`PASS_DEPENDENCIES`], drawn after every pass as
    /// [`reference_edges`] (after [`Database::relationships`]).
    pub references: References,
    /// How many resource IDs in payloads name resources outside the deployment, by [`PASS_REFERENCES`].
    pub external_references: usize,
    /// How many of the template's `dependsOn` match no listed resource, by [`PASS_DEPENDENCIES`] with a template.
    pub unmatched_dependencies: Option<usize>,
    /// The extraction's `metadata.limitations`: [`LIMITATIONS`], and any a pass adds.
    pub limitations: Vec<String>,
    /// More metadata of the extraction, beside its source, references, limitations, unmatched dependencies and what is
    /// destroyed.
    pub metadata: Map<String, Value>,
}

impl<'c> Database<'c> {
    /// What passes start from for the revision `cx` examines.
    pub fn new(cx: &'c Context) -> Self {
        Database {
            cx,
            document: ABSENT.clone(),
            template: None,
            secrets: Secrets::default(),
            back_references: BACK_REFERENCES.iter().map(|name| (*name).to_owned()).collect(),
            resources: Resources::new(),
            destroyed: vec![],
            entities: BTreeMap::new(),
            relationships: vec![],
            references: References::new(),
            external_references: 0,
            unmatched_dependencies: None,
            limitations: LIMITATIONS.iter().map(|limitation| (*limitation).to_owned()).collect(),
            metadata: Map::new(),
        }
    }

    /// The what-if pass: the result `inputs.whatIfJsonPath` names, with the template `inputs.templateJsonPath` names,
    /// else the ones `az` writes (with trust) for `inputs.templateFile`.
    pub fn read_what_if(&mut self) -> Result<()> {
        let (cx, root, definition) = (self.cx, self.cx.root(), self.cx.definition());
        let inputs = &definition["inputs"];
        let (document, template) = if inputs.get("whatIfJsonPath").is_some() {
            let file = input(definition, "whatIfJsonPath", None)?;
            if !cx.subject_exists(file)? {
                return Ok(());
            }
            let template = match inputs.get("templateJsonPath") {
                Some(_) => {
                    let template = input(definition, "templateJsonPath", None)?;
                    match cx.input_exists(template)? {
                        true => Some(read_json(root, template)?),
                        false => None,
                    }
                }
                None => None,
            };
            (read_json(root, file)?, template)
        } else {
            match native(root, definition, cx)? {
                Some(native) => native,
                None => return Ok(()),
            }
        };
        (self.document, self.template) = (document, template);
        Ok(())
    }

    /// The resources pass: each resource the changes leave, with its change and safe values, and those they delete.
    /// A result that isn't an object, failed, or lists a change what-if doesn't document fails.
    pub fn list_resources(&mut self) -> Result<()> {
        object(&self.document, "what-if result")?;
        let result = succeeded(&self.document)?;
        (self.resources, self.destroyed) = listed(result, &self.secrets, &self.back_references)?;
        Ok(())
    }

    /// The containment pass: each resource's entity, inside its nearest listed ancestor or else its resource group.
    pub fn contain(&mut self) -> Result<()> {
        let (entities, edges) = contain(&self.resources);
        self.entities.extend(entities);
        self.relationships.extend(edges);
        Ok(())
    }

    /// The references pass: the resource IDs in each resource's payload, attached to the nearest listed resource.
    pub fn find_references(&mut self) -> Result<()> {
        let (found, external) = references(&self.resources, &self.back_references);
        for (pair, reference) in found {
            let existing = self.references.entry(pair).or_default();
            existing.attributes.extend(reference.attributes);
            existing.depends_on |= reference.depends_on;
        }
        self.external_references += external;
        Ok(())
    }

    /// The dependencies pass: with a compiled template, the dependencies its `dependsOn` declares between listed
    /// resources.
    pub fn add_dependencies(&mut self) -> Result<()> {
        if let Some(template) = &self.template {
            self.unmatched_dependencies = Some(template_dependencies(template, &self.resources, &mut self.references)?);
        }
        Ok(())
    }

    /// The extraction: the entities, the relationships and then the references, and the metadata.
    fn extraction(self) -> Result<Value> {
        let mut drawn = self.relationships;
        drawn.extend(reference_edges(&self.references));
        let mut relationships: BTreeMap<String, Value> = BTreeMap::new();
        for edge in drawn {
            let Some(id) = edge["id"].as_str() else {
                bail!("A relationship has no id: {edge}");
            };
            relationships.entry(id.to_owned()).or_insert(edge);
        }
        let mut metadata = json!({
            "source": "Azure Resource Manager what-if",
            "sourceConfidence": "authoritative",
            "externalReferences": self.external_references,
            "limitations": self.limitations,
        });
        if let Some(unmatched) = self.unmatched_dependencies {
            metadata["unmatchedTemplateDependencies"] = json!(unmatched);
        }
        if !self.destroyed.is_empty() {
            metadata["destroyed"] = json!(self.destroyed);
        }
        if let Some(metadata) = metadata.as_object_mut() {
            metadata.extend(self.metadata);
        }
        let mut extraction = projections_extractor_sdk::extraction(
            "architecture/v0",
            self.entities.into_values().collect(),
            relationships.into_values().collect(),
            Some(metadata),
        );
        extraction["vocabularies"] = json!([VOCABULARY]);
        Ok(extraction)
    }
}

/// The extraction `passes` make of the revision `cx` examines: the built-in's, for [`defaults`].
pub fn extract(cx: &Context, passes: Passes) -> Result<Value> {
    let mut database = Database::new(cx);
    for pass in &passes.0 {
        pass.run(&mut database)?;
    }
    database.extraction()
}

/// Runs `passes` as an extractor process: reads the request on stdin and writes the extraction on stdout (see
/// [`projections_extractor_sdk::main`]).
pub fn main(passes: Passes) -> ExitCode {
    projections_extractor_sdk::main(EXTRACTOR, |cx| extract(cx, passes))
}

#[cfg(test)]
mod tests;
