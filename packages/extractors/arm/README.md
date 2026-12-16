---
description: "The core of azure-what-if, public so a team composes its own conventions on top"
---

# ARM

`projections-extractor-arm` is the core of the
[`azure-what-if`](../azure-what-if/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_arm::extract(cx, projections_extractor_arm::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_arm::main(defaults().after(PASS_REFERENCES, [vaults()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-arm = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `parse_id(id)` reads an Azure Resource Manager resource ID into a
  `ResourceId`: its `key` (lower-cased, since ARM IDs are case-insensitive), its
  full `resource_type`, its `names` (`vnet-shop/app` for a subnet), its
  `resource_group` and its `parent` (the resource it is a child or an extension
  of). `ancestors(key)` and `is_ancestor(ancestor, key)` follow parents.
- `Secrets` says which properties hold secrets by their names, since ARM marks
  no value sensitive: `words` that say a name holds one (`SECRET_WORDS`) and the
  `identifiers` endings that say it only names one (`IDENTIFIER_SUFFIXES`).
  `Secrets::safe(value)` replaces their values with `(sensitive value)` and
  unevaluated template expressions with `(known after deployment)`, and drops
  `BOOKKEEPING`.
- `resource_ids(payload)` finds every resource ID in a payload, with its
  readable property path (`ipConfigurations.subnet`). `BACK_REFERENCES` are the
  read-only properties ARM fills in on the referenced resource, which are
  neither references nor values. Each is such a path (`settings.owner` for
  `properties.settings.owner.id`), and `remove_path` leaves one out of a
  payload's values.
- `Expressions { template }.evaluate(text)` evaluates the literal template
  expressions Bicep emits in names and `dependsOn`: string literals, `format`,
  `concat`, `parameters` with literal defaults, `variables` and `resourceId`.
- `native(root, definition, cx)` runs the user's Azure CLI (with trust):
  `az deployment <scope> what-if`, and `az bicep build` for a Bicep template.
- `listed`, `contain`, `references`, `template_dependencies` and
  `reference_edges` are what the passes run, over the `Resources` (each with its
  `id`, `entity` and raw `payload`) and the `References` (each with its
  `attributes` and whether a `dependsOn` declares it).
  `lookup(resources, type, name)` finds the one listed resource with a type and
  name, as a template names it.

Entity IDs are resource IDs, lower-cased, so they start with `/subscriptions/`;
relationship IDs are the SDK's `relationship(kind, from, to)`'s. An item a pass
adds uses an ID prefix of its own (`team:`), so it never collides with the
built-in's.

## Passes

A `Pass` is a named step over the `Database` passes share: the extractor's
context (`cx`), the what-if `document` and compiled `template`, the `secrets`
and `back_references` rules, and the `resources`, `entities`, `relationships`,
`references` and metadata they draw. `defaults()` is, in order:

| Pass           | What it does                                                                                                           |
| -------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `what-if`      | Reads `inputs.whatIfJsonPath`'s result and `inputs.templateJsonPath`'s template, or runs `az` with trust.              |
| `resources`    | Lists the resources the changes leave, each with its change and its values read with `secrets`, and those they delete. |
| `containment`  | Draws each resource's entity inside its nearest listed ancestor, else its resource group, with the groups it needs.    |
| `references`   | Joins resources by the resource IDs in their payloads, except `back_references`; counts those outside the deployment.  |
| `dependencies` | With a template, marks the references its `dependsOn` declares and adds the dependencies it declares alone.            |

The references are drawn after every pass, so a pass after `references` adds its
own to `database.references`. Compose with `before`, `after`, `replace` and
`without`, by pass name. A composition that names a pass it doesn't have fails,
naming the passes it has. Change `secrets` or `back_references` before
`resources`; annotate a resource's entity after `resources` or `containment`;
add references after `references`.

## Extending

Teams record relationships Azure doesn't know about, and name their secrets in
ways of their own. These passes add a reference from each resource to the Key
Vault its `keyVault` tag names, and replace the values of properties whose names
have `pepper` in them:

```rust
use projections_extractor_arm::{PASS_REFERENCES, PASS_RESOURCES, Pass, defaults, lookup};

/// A property whose name has `pepper` in it holds a secret.
fn peppers() -> Pass {
    Pass::new("peppers", |database| {
        database.secrets.words.push("pepper".into());
        Ok(())
    })
}

/// A resource's `keyVault` tag names the vault it reads its secrets from.
fn vaults() -> Pass {
    Pass::new("vaults", |database| {
        for (key, resource) in &database.resources {
            let Some(name) = resource.payload["tags"]["keyVault"].as_str() else { continue };
            if let Some(vault) = lookup(&database.resources, "Microsoft.KeyVault/vaults", name) {
                let reference = database.references.entry((key.clone(), vault)).or_default();
                reference.attributes.insert("tags.keyVault".into());
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    let passes = defaults().before(PASS_RESOURCES, [peppers()]).after(PASS_REFERENCES, [vaults()]);
    projections_extractor_arm::main(passes)
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that the tagged
virtual machine references its vault, that its pepper is replaced, and that the
extraction is otherwise the built-in's.

## Tests

```sh
cargo test -p projections-extractor-arm
```

The built-in's output, pinned on its fixtures, is
[`azure-what-if`](../azure-what-if/README.md#tests)' test.
