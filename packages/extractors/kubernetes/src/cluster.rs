//! What stages share ([`Cluster`]): the resources the manifests declare and the relationships between them.

use crate::documents::Unstable;
use crate::object::Object;
use crate::values::{UNSTABLE, values};
use crate::{LIMITATIONS, infrastructure};
use projections_extractor_sdk::relationship;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// How many skipped files and objects the limitations list; the rest are counted.
const LISTED: usize = 5;

/// One resource, an `architecture/v0` entity, and the object it was read from: none for a namespace that objects are
/// in but no manifest declares.
pub struct Resource {
    pub entity: Value,
    pub object: Option<Object>,
}

impl Resource {
    /// The resource of an object the manifests declare: a namespace is a boundary around what is in it.
    pub fn of(object: Object) -> Self {
        let namespace = object.kind() == "Namespace" && object.group().is_empty();
        let mut data = Map::new();
        if !object.group().is_empty() {
            // As a resource provider's, the type is qualified by its group.
            data.insert("type".into(), json!(format!("{}/{}", object.group(), object.kind())));
            data.insert("provider".into(), json!(object.group()));
        } else {
            data.insert("type".into(), json!(object.kind()));
        }
        data.insert("apiVersion".into(), json!(object.api_version()));
        if let Some(namespace) = &object.namespace {
            data.insert("namespace".into(), json!(namespace));
        }
        let values = values(&object);
        if !values.is_empty() {
            data.insert("values".into(), Value::Object(values));
        }
        let mut evidence = json!({"kind": "file", "source": object.source});
        if let Some(line) = object.line {
            evidence["location"] = json!({"line": line});
        }
        Resource {
            entity: json!({
                "id": object.id(),
                "kind": if namespace { "resource-group" } else { "resource" },
                "label": object.label(),
                "data": data,
                "confidence": "authoritative",
                "evidence": [evidence],
            }),
            object: Some(object),
        }
    }

    /// Its ID.
    pub fn id(&self) -> &str {
        self.entity["id"].as_str().unwrap_or_default()
    }
}

/// One reference: the resource that makes it, the ID of the one it names, and the field that names it.
pub struct Reference {
    pub from: String,
    pub to: String,
    pub attribute: String,
}

/// What stages share: the resources, in the order they were read, the relationships between them, and more metadata.
pub struct Cluster {
    pub resources: Vec<Resource>,
    /// The relationships stages add themselves, such as a namespace's around what is in it; references are added with
    /// [`Cluster::refer`].
    pub relationships: Vec<Value>,
    /// More metadata of the extraction, beside its source, counts and limitations.
    pub metadata: Map<String, Value>,
    references: BTreeMap<(String, String), BTreeSet<String>>,
    unresolved: BTreeSet<(String, String)>,
    limitations: Vec<String>,
}

impl Cluster {
    pub(crate) fn new(objects: Vec<Object>) -> Self {
        Cluster {
            resources: objects.into_iter().map(Resource::of).collect(),
            relationships: vec![],
            metadata: Map::new(),
            references: BTreeMap::new(),
            unresolved: BTreeSet::new(),
            limitations: vec![],
        }
    }

    /// Replaces the values that are made up on each render, so two renders of one chart are the same resources.
    pub(crate) fn settle(&mut self, unstable: &Unstable) {
        let mut replaced = 0;
        for resource in &mut self.resources {
            let Some(paths) = unstable.values.get(resource.id()) else {
                continue;
            };
            let values = &mut resource.entity["data"]["values"];
            for path in paths {
                values[path] = json!(UNSTABLE);
            }
            replaced += paths.len();
        }
        if replaced > 0 {
            self.limitations.push(format!(
                "The chart makes up {replaced} {} each time it is rendered, such as a random password's checksum. Each reads `{UNSTABLE}`, so a change to one doesn't show.",
                if replaced == 1 { "value" } else { "values" }
            ));
        }
        if unstable.names > 0 {
            self.limitations.push(format!(
                "The chart makes up the {} each time it is rendered, so a comparison shows {} removed and added.",
                if unstable.names == 1 {
                    "name of 1 object".to_owned()
                } else {
                    format!("names of {} objects", unstable.names)
                },
                if unstable.names == 1 { "it" } else { "them" }
            ));
        }
    }

    /// The objects the manifests declare.
    pub fn objects(&self) -> impl Iterator<Item = &Object> {
        self.resources.iter().filter_map(|resource| resource.object.as_ref())
    }

    /// The resource with the ID `id`, if there is one.
    pub fn resource(&mut self, id: &str) -> Option<&mut Resource> {
        self.resources.iter_mut().find(|resource| resource.id() == id)
    }

    /// Adds references between resources. Several from one resource to another are one relationship, which lists the
    /// fields that make them. One to an object the manifests don't declare is counted in
    /// `metadata.unresolvedReferences` instead.
    pub fn refer(&mut self, references: impl IntoIterator<Item = Reference>) {
        let known: BTreeSet<&str> = self.resources.iter().map(Resource::id).collect();
        for Reference { from, to, attribute } in references {
            if known.contains(to.as_str()) {
                self.references.entry((from, to)).or_default().insert(attribute);
            } else {
                self.unresolved.insert((from, to));
            }
        }
    }

    /// Removes the resource `id`, what it contains when it is a namespace, and every relationship to or from them.
    pub fn remove(&mut self, id: &str) {
        let mut removed = BTreeSet::from([id.to_owned()]);
        removed.extend(
            self.relationships
                .iter()
                .filter(|edge| edge["kind"] == "contains" && edge["from"] == id)
                .filter_map(|edge| edge["to"].as_str().map(str::to_owned)),
        );
        let touches = |from: &str, to: &str| removed.contains(from) || removed.contains(to);
        self.resources.retain(|resource| !removed.contains(resource.id()));
        self.relationships
            .retain(|edge| !touches(edge["from"].as_str().unwrap_or_default(), edge["to"].as_str().unwrap_or_default()));
        self.references.retain(|(from, to), _| !touches(from, to));
        self.unresolved.retain(|(from, _)| !removed.contains(from));
    }

    /// The extraction, naming some of what was `skipped` in its limitations.
    pub(crate) fn into_extraction(self, skipped: &[String]) -> Value {
        let mut limitations: Vec<String> = LIMITATIONS.map(str::to_owned).into();
        limitations.extend(self.limitations.iter().cloned());
        limitations.extend(skipped.iter().take(LISTED).map(|note| format!("Skipped {note}.")));
        if skipped.len() > LISTED {
            limitations.push(format!("Skipped {} more.", skipped.len() - LISTED));
        }
        let objects = self.objects().count();
        let mut metadata = self.metadata;
        metadata.insert("source".into(), json!("Kubernetes manifests"));
        metadata.insert("planned".into(), json!(false));
        metadata.insert("objects".into(), json!(objects));
        metadata.insert("unresolvedReferences".into(), json!(self.unresolved.len()));
        metadata.insert("limitations".into(), json!(limitations));
        let mut relationships = self.relationships;
        relationships.extend(self.references.into_iter().map(|((from, to), attributes)| {
            let mut edge = relationship("references", &from, &to);
            edge["confidence"] = json!("derived");
            edge["data"] = json!({"attributes": attributes});
            edge
        }));
        let mut entities: Vec<Value> = self.resources.into_iter().map(|resource| resource.entity).collect();
        let id = |item: &Value| item["id"].as_str().unwrap_or_default().to_owned();
        entities.sort_by_key(id);
        relationships.sort_by_key(id);
        infrastructure(entities, relationships, Value::Object(metadata))
    }
}
