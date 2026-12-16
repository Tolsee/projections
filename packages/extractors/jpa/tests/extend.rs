//! The extension conformance test (docs/design/decomposable-built-ins.md): a team's physical naming strategy composed
//! on top of the built-in's default composition, through the public library alone, without changing the built-in. Its
//! pass is the example the README's "Extending" section shows.

use projections_extractor_jpa::{PASS_SCHEMA, Pass, Passes, defaults, extract};
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;

const ORDER: &str = r#"package com.example.shop;

import jakarta.persistence.*;
import java.util.*;

@Entity
public class PurchaseOrder {
    @Id Long id;
    @ManyToOne Customer customer;
    @ManyToMany Set<Coupon> appliedCoupons;
    @ElementCollection List<String> giftNotes;
}
"#;

const CUSTOMER: &str = r#"package com.example.shop;

import jakarta.persistence.*;

@Entity
public class Customer {
    @Id Long id;
    @Column(name = "emailAddress") String email;
}
"#;

const COUPON: &str = r#"package com.example.shop;

import jakarta.persistence.*;

@Entity @Table(name = "\"LegacyCoupon\"")
public class Coupon {
    @Id String code;
}
"#;

/// The team's `PhysicalNamingStrategy`: Spring Boot's names, every table prefixed with `shop_`.
fn shop_naming() -> Pass {
    Pass::new("shop-naming", |database| {
        let base = database.naming.clone();
        database.naming = base
            .clone()
            .tables(move |logical| format!("shop_{}", base.table(logical)))
            .named("shop");
        Ok(())
    })
}

/// The convention on top of the built-in.
fn compose() -> Passes {
    defaults().before(PASS_SCHEMA, [shop_naming()])
}

/// The extraction `passes` make of the shop, with Spring Boot's naming.
fn extraction(passes: Passes) -> Value {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    for (name, text) in [("PurchaseOrder", ORDER), ("Customer", CUSTOMER), ("Coupon", COUPON)] {
        let path = root.join(format!("src/main/java/com/example/shop/{name}.java"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let definition = json!({"id": "schema", "extractor": "jpa-schema", "inputs": {"naming": "spring-boot"}});
    let cx = testing::context(&root, definition).with_files(repository_files(&root).unwrap());
    testing::extract(&cx, |cx| extract(cx, passes)).unwrap()
}

fn of_kind<'a>(extraction: &'a Value, kind: &'a str) -> impl Iterator<Item = &'a Value> {
    extraction["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(move |entity| entity["kind"] == kind)
}

/// The tables, by label.
fn tables(extraction: &Value) -> BTreeSet<String> {
    of_kind(extraction, "table")
        .map(|table| table["label"].as_str().unwrap().to_owned())
        .collect()
}

/// Each column as `<table label>.<column> <type>`, and each constraint as `<table label> <type> <columns> -> <target
/// label>`.
fn shape(extraction: &Value) -> BTreeSet<String> {
    let label = |id: &Value| {
        of_kind(extraction, "table")
            .find(|table| &table["id"] == id)
            .map(|table| table["label"].as_str().unwrap().to_owned())
            .unwrap_or_default()
    };
    let columns = of_kind(extraction, "column").map(|column| {
        let data = &column["data"];
        format!("{}.{} {}", label(&data["table"]), column["label"].as_str().unwrap(), data["type"])
    });
    let constraints = of_kind(extraction, "constraint").map(|constraint| {
        let data = &constraint["data"];
        format!(
            "{} {} {} -> {}",
            label(&data["table"]),
            data["type"],
            data["columns"],
            label(&data["target"])
        )
    });
    columns.chain(constraints).collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_teams_naming_strategy_composes_on_the_default() {
    let built_in = extraction(defaults());
    let extended = extraction(compose());

    assert_eq!(
        tables(&built_in),
        set(&[
            "LegacyCoupon",
            "customer",
            "purchase_order",
            "purchase_order_applied_coupons",
            "purchase_order_gift_notes",
        ])
    );
    // Every table the strategy names is prefixed: an entity's, a collection table's, and a join table's, whose implicit
    // name is built from its owner's prefixed name and prefixed again, as Hibernate does. A quoted name is kept as
    // written.
    assert_eq!(
        tables(&extended),
        set(&[
            "LegacyCoupon",
            "shop_customer",
            "shop_purchase_order",
            "shop_shop_purchase_order_applied_coupons",
            "shop_purchase_order_gift_notes",
        ])
    );
    assert_eq!(extended["metadata"]["naming"], "shop");

    // Everything else is as the built-in draws it: the same columns, keys and foreign keys, on the renamed tables.
    let unprefixed: BTreeSet<String> = shape(&extended).iter().map(|line| line.replace("shop_", "")).collect();
    assert_eq!(unprefixed, shape(&built_in));
    for key in ["entities", "relationships"] {
        assert_eq!(
            extended[key].as_array().unwrap().len(),
            built_in[key].as_array().unwrap().len(),
            "{key}"
        );
    }
}

#[test]
fn a_composition_naming_a_pass_it_lacks_fails() {
    let root = tempfile::tempdir().unwrap();
    let definition = json!({"id": "schema", "extractor": "jpa-schema", "inputs": {}});
    let cx = testing::context(root.path(), definition).with_files(vec![]);
    let error = extract(&cx, defaults().after("tables", [shop_naming()])).unwrap_err().to_string();
    assert!(
        error.contains("a pass after `tables`") && error.contains("files, schema, entities"),
        "{error}"
    );
}
