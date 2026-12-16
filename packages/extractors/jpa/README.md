---
description: "The core of jpa-schema, public so a team composes its own naming conventions on top"
---

# JPA

`projections-extractor-jpa` is the core of the
[`jpa-schema`](../jpa-schema/README.md) built-in, public so a team can encode
its own schema conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_jpa::extract(cx, projections_extractor_jpa::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_jpa::main(defaults().before(PASS_SCHEMA, [naming()]))
}
```

It parses Java and Kotlin itself, with no JDK, and uses the
[Rust extractor SDK](../sdk/README.md). Add it from this repository at the
release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-jpa = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `parse(sources)` parses Java and Kotlin sources into `Source`s (a path and its
  `Unit`): the package, `Import`s and `TypeDecl`s, each of a `TypeKind` with its
  `Annotation`s (their `Arg`s and `Expr` values), its `Field`s (with their
  `TypeRef`s) and its nested types. A pass can read them, or add to them before
  `schema` maps them. A source that names the persistence package and doesn't
  parse fails; any other is skipped.
- `schema(sources, naming)` maps their JPA annotations, following JPA's defaults
  as Hibernate applies them, to a `Schema`: its `Table`s (each with a `TableKey`
  of namespace and name, its `Origin`, `Column`s, `Key`s and `Foreign` keys),
  the `Enumeration`s columns store, and what wasn't resolved. Each item's `Span`
  is its source and line.
- `entities(schema, sources)` draws a schema as `database/v0` entities and
  relationships, and `extract_sources(sources, naming)` runs all three on
  sources in memory.
- `select(cx, files, inputs)` picks the sources `inputs.sources` and
  `inputs.exclude` name, and `declares_entity(path, source)` says whether a
  source declares an entity.

### Naming

`Naming` is a physical naming strategy: the physical name of each table, column
and namespace (schema or catalog) a mapping names, and a join table's implicit
name. `Naming::jpa()` keeps JPA's names, as Hibernate's default strategy does,
and names a join table `<owning table>_<other table>`; `Naming::spring_boot()`
is Spring Boot's (`snake_case` for every name, and `<owning table>_<attribute>`
for a join table). A strategy of your own, as a `PhysicalNamingStrategy` of your
own applies it, is one of these with `tables`, `columns`, `namespaces` or
`join_tables` replaced, and `named` for the name `metadata.naming` reports. As
in Hibernate, the table naming applies to every table: a join table's implicit
name, built from the owning and other tables' physical names, is then named by
`tables` too. A quoted name never reaches it: it is kept as written.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), the `naming`, the parsed `sources`, the mapped `schema`, and the
`entities`, `relationships` and more `metadata`. `defaults()` is, in order:

| Pass       | What it does                                                                                   |
| ---------- | ---------------------------------------------------------------------------------------------- |
| `files`    | Selects the naming `inputs.naming` names, and reads and parses the selected sources.           |
| `schema`   | Maps the sources' annotations to tables, columns, keys and enums, with the naming's names.     |
| `entities` | Draws each table, its columns, keys and indexes, the foreign keys between them, and the enums. |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Set the naming before `schema`; change the tables mapped after it, or the
entities after `entities`. With `inputs.snapshot`, the extraction is the
pre-exported schema and no pass runs.

## Extending

A team whose `PhysicalNamingStrategy` prefixes every table (`shop_orders`) draws
the wrong names with either built-in naming. This pass applies it before
`schema`, on top of the naming `inputs.naming` selects:

```rust
use projections_extractor_jpa::{PASS_SCHEMA, Pass, defaults};

fn naming() -> Pass {
    Pass::new("shop-naming", |database| {
        let base = database.naming.clone();
        database.naming = base
            .clone()
            .tables(move |logical| format!("shop_{}", base.table(logical)))
            .named("shop");
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_jpa::main(defaults().before(PASS_SCHEMA, [naming()]))
}
```

Entity, join and collection tables are all prefixed, and foreign keys follow
them. A join table's implicit name is built from its owner's prefixed name and
then prefixed again (`shop_shop_purchase_order_applied_coupons`), as Hibernate
names it under such a strategy.

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes this pass on top of the default and checks that the extraction
has the built-in's columns, keys and foreign keys, on the prefixed tables.

## Tests

```sh
cargo test -p projections-extractor-jpa
```

The built-in's output, pinned on its fixtures, is
[`jpa-schema`](../jpa-schema/README.md#tests)' test.
