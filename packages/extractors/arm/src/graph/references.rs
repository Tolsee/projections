//! References: resource IDs in a payload, attached to the nearest listed resource they name.

use super::{KIND_RESOURCE, References, Resource, Resources};
use crate::payload::resource_ids;
use crate::resource_id::{ResourceId, ancestors, parse_id};
use std::collections::BTreeSet;

/// The references between listed resources, from the resource IDs in their payloads, and how many point outside them.
/// A property path in `back_references` isn't a reference.
pub fn references(resources: &Resources, back_references: &[String]) -> (References, usize) {
    let mut links = References::new();
    let mut external = 0;
    for resource in resources.values() {
        let found = resource_ids(&resource.payload);
        let own = ancestors(&resource.id.key);
        for (attribute, target) in found {
            if back_references.contains(&attribute) {
                continue;
            }
            match resolve(resources, resource, &own, &target) {
                Some(to) if !ancestors(&to).contains(&resource.id.key) => {
                    links.entry((resource.id.key.clone(), to)).or_default().attributes.insert(attribute);
                }
                Some(_) => {}
                // A reference into the resource itself or its ancestors is containment.
                None if target.key == resource.id.key
                    || own.contains(&target.key)
                    || target.key.starts_with(&format!("{}/", resource.id.key)) => {}
                None => external += 1,
            }
        }
    }
    (links, external)
}

/// The key of the nearest listed resource at or above `target`, stopping at `resource`, the referrer, or `own`, its
/// [`ancestors`](crate::ancestors).
pub fn resolve(resources: &Resources, resource: &Resource, own: &BTreeSet<String>, target: &ResourceId) -> Option<String> {
    let mut candidate = Some(target.key.clone());
    while let Some(key) = candidate {
        if key == resource.id.key || own.contains(&key) {
            return None;
        }
        if resources.get(&key).is_some_and(|r| r.entity["kind"] == KIND_RESOURCE) {
            return Some(key);
        }
        candidate = parse_id(&key).and_then(|i| i.parent);
    }
    None
}
