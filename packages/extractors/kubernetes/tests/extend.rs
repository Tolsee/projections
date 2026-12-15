//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's cluster conventions composed on top
//! of the built-in's default composition, through the public library alone, without changing the built-in. Its passes
//! are the example the README's "Extending" section shows.

use projections_extractor_kubernetes::{Manifest, PASS_ACCESS, Pass, Passes, Reference, defaults, extract, object_id};
use serde_json::{Map, Value};

/// An owned workload that reads a Secret which a custom resource creates, and an object of a local tool.
const MANIFESTS: &str = "\
apiVersion: apps/v1
kind: Deployment
metadata: {name: api, namespace: shop, annotations: {example.com/owner: payments}}
spec: {template: {spec: {containers: [{name: api, envFrom: [{secretRef: {name: db}}]}]}}}
---
apiVersion: v1
kind: Secret
metadata: {name: db, namespace: shop}
---
apiVersion: vault.example.com/v1
kind: VaultSecret
metadata: {name: db, namespace: shop}
spec: {target: db}
---
apiVersion: v1
kind: ConfigMap
metadata: {name: local, namespace: shop, annotations: {example.com/local: 'true'}}
";

/// The team's conventions: an object's owner annotation is a field of its own, a VaultSecret refers to the Secret it
/// creates, and an object only for local use isn't shown.
fn conventions() -> Pass {
    Pass::new("conventions", |cluster| {
        let (mut local, mut creates) = (vec![], vec![]);
        for resource in &mut cluster.resources {
            let Some(object) = &resource.object else { continue };
            if object.annotation("example.com/local") == Some("true") {
                local.push(object.id());
            }
            if object.kind() == "VaultSecret"
                && let Some(target) = object.value["spec"]["target"].as_str()
            {
                creates.push(Reference {
                    from: object.id(),
                    to: object_id("", "Secret", object.namespace.as_deref(), target),
                    attribute: "spec.target".into(),
                });
            }
            if let Some(owner) = object.annotation("example.com/owner") {
                resource.entity["data"]["owner"] = owner.into();
            }
        }
        cluster.refer(creates);
        for id in local {
            cluster.remove(&id);
        }
        Ok(())
    })
}

/// The extraction `passes` make: its entities by ID, and its relationships as `from -> to`.
fn extraction(passes: Passes) -> (Map<String, Value>, Vec<String>) {
    let (extraction, _) = extract(&[Manifest::selected("shop.yaml", MANIFESTS.to_owned())], None, passes).unwrap();
    let entities = extraction["entities"].as_array().unwrap();
    let relationships = extraction["relationships"].as_array().unwrap();
    (
        entities
            .iter()
            .map(|entity| (entity["id"].as_str().unwrap().to_owned(), entity.clone()))
            .collect(),
        relationships
            .iter()
            .map(|edge| format!("{} -> {}", edge["from"].as_str().unwrap(), edge["to"].as_str().unwrap()))
            .collect(),
    )
}

#[test]
fn a_teams_cluster_conventions_compose_on_the_default() {
    let (mut built_in, mut built_in_relationships) = extraction(defaults());
    let (mut extended, mut relationships) = extraction(defaults().after(PASS_ACCESS, [conventions()]));

    let api = extended.get_mut("apps/Deployment:shop/api").unwrap();
    assert_eq!(api["data"].as_object_mut().unwrap().remove("owner"), Some("payments".into()));

    let created = "vault.example.com/VaultSecret:shop/db -> Secret:shop/db";
    assert!(relationships.iter().any(|edge| edge == created), "{relationships:?}");
    relationships.retain(|edge| edge != created);

    // The local object is gone, with its namespace's relationship to it.
    assert!(built_in.remove("ConfigMap:shop/local").is_some());
    built_in_relationships.retain(|edge| !edge.contains("ConfigMap:shop/local"));

    // Everything else is as the built-in reads it.
    assert_eq!(extended, built_in);
    assert_eq!(relationships, built_in_relationships);
}

#[test]
fn removing_a_namespace_removes_what_is_in_it() {
    let drop = Pass::new("drop", |cluster| {
        cluster.remove("Namespace:shop");
        Ok(())
    });
    let (entities, relationships) = extraction(defaults().after(PASS_ACCESS, [drop]));
    assert!(entities.is_empty() && relationships.is_empty(), "{entities:?} {relationships:?}");
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let manifests = [Manifest::selected("shop.yaml", MANIFESTS.to_owned())];
    let error = extract(&manifests, None, defaults().before("services", [conventions()]))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("a pass before `services`") && error.contains("namespaces, networking, workloads, scaling, access"),
        "{error}"
    );
}
