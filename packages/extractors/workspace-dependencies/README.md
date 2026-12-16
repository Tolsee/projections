---
description: "A Node workspace's packages and dependencies (graph/v0)"
---

# Workspace dependencies — `graph/v0`

Reads a Node workspace the way its package manager does: which packages are
workspaces, what each declares, what the lockfile resolved each declaration to,
and what those packages depend on in turn, transitively. The result is the
dependency graph the `dependencies` renderer (part of the graph renderer)
presents: what pulls in what, and how a change reshapes it. It supports npm,
Yarn and Bun `workspaces` and pnpm's `pnpm-workspace.yaml`, and reads
`package-lock.json` (or `npm-shrinkwrap.json`), `pnpm-lock.yaml`, `yarn.lock`
from Yarn classic and Yarn Berry, and Bun's text `bun.lock`.

Reading manifests and lockfiles executes nothing and does not require `--trust`.
This is the default projection the CLI uses when a revision has no authored
definitions; it is only applied to revisions with a root `package.json`.

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `root` | Repository-relative workspace root. Default `"."`. Manifests, the workspace file and the lockfile are read relative to it. |
| `packageManager` | `npm`, `pnpm`, `yarn` or `bun`, overriding detection. |

The root `package.json` is required: a revision without one fails rather than
producing an empty graph.

## Package manager

The package manager decides how workspaces are selected and which lockfile is
read. It is, in order: `inputs.packageManager`; the root manifest's
[`packageManager`](https://nodejs.org/api/packages.html#packagemanager) field;
the one kind of lockfile present; pnpm when only `pnpm-workspace.yaml` exists;
otherwise npm. Lockfiles from several managers without either setting are an
error. Yarn classic and Berry are told apart by the lockfile (Berry's has
`__metadata`) or, without one, by the `packageManager` version.

| Manager            | Workspaces                       | Lockfile                                                                      |
| ------------------ | -------------------------------- | ----------------------------------------------------------------------------- |
| npm                | `package.json` `workspaces`      | `package-lock.json` / `npm-shrinkwrap.json`, lockfile version 2 or 3 (npm 7+) |
| pnpm               | `pnpm-workspace.yaml` `packages` | `pnpm-lock.yaml`, lockfile versions 5 to 9                                    |
| Yarn classic (1.x) | `package.json` `workspaces`      | `yarn.lock` v1                                                                |
| Yarn Berry (2+)    | `package.json` `workspaces`      | `yarn.lock` (YAML, `__metadata`)                                              |
| Bun                | `package.json` `workspaces`      | `bun.lock` (JSON with trailing commas), lockfile versions 0 to 2 (Bun 1.2+)   |

Workspace patterns select directories containing a `package.json`, never inside
`node_modules`. They support `*`, `**`, `?` and `{a,b}` alternatives; `!pattern`
excludes directories, except under **Yarn classic, which ignores negated
patterns** (as `yarn workspaces info` shows), so the extractor keeps those
packages and records the ignored patterns in `metadata.ignoredPatterns`.
Character classes and extended globs are rejected rather than approximated. A
pattern is matched against the member's manifest, as
[pnpm does](https://github.com/pnpm/pnpm/blob/v10.33.0/fs/find-packages/src/index.ts#L67-L73),
so `**` matches no directories as well as any: `dir/**` selects `dir` itself
when it has a `package.json`, as npm, pnpm, Yarn classic and Bun list it. Yarn
Berry leaves out the directory a pattern's wildcards start from (`dir` in
`dir/**`, but not `a/x/b` in `a/**/b/**`), as `yarn workspaces list` shows.

Lockfiles are parsed, not resolved by running the package manager: its read-only
commands either need an installed `node_modules` (`yarn list`, `pnpm list`), may
download the package manager itself, or would make this default projection
require `--trust`. Each lockfile is read with the manager's own resolution
rules:

- **npm:** a dependency declared by the package in `dir` resolves to the nearest
  `dir/node_modules/<name>` entry, walking up to `node_modules/<name>`; `link`
  entries are workspace links.
- **pnpm:** the importer for the package's directory records each dependency's
  version, without the peer suffix (`1.2.3(react@18.2.0)`); `link:` versions are
  workspace links; alias versions name the real package (`is-number@6.0.0`).
  `catalog:` specifiers resolve the same way, since the importer records the
  version the catalog entry resolved to. pnpm 11 and later may write a boot
  document (config dependencies and the pnpm version) before the project
  lockfile; only the last YAML document, the project's own graph, is read.
- **Yarn classic:** the `name@range` descriptor's entry; a workspace dependency
  without one is linked to the workspace.
- **Yarn Berry:** the `name@range` descriptor, with `npm:` added to ranges that
  have no protocol, as Berry does; `@workspace:` resolutions are workspace
  links.
- **Bun:** the `packages` entry for the workspace's own install
  (`<workspace name>/<name>`), else the top-level `<name>`; `@workspace:`
  resolutions are workspace links, and an alias's entry names the real package.

`bun.lock` versions 0 to 3 are read. Version 1 stopped listing a workspace
package's dependencies in its `packages` entry, version 2 only made Bun's own
parsing stricter, and version 3 lets `overrides` values be objects of scoped
rules (`"is-even": { "is-odd": "0.1.2" }`, `"is-number@^6": { ".": "6.0.0" }`).
None changed how `packages` records what was installed, which is what is read:
an override's effect is already there. A newer version fails with a message
naming it, which `projections doctor` and `projections explore` also report.

Bun before 1.2 wrote only the binary `bun.lockb`, which isn't read: with it the
graph has the declared ranges without resolved versions, and
`metadata.limitations` says to run `bun install --save-text-lockfile` once,
which writes `bun.lock`.

Installed packages' own dependencies are read from the same lockfile:

- **npm:** each `node_modules/…` entry's `dependencies` and
  `optionalDependencies`, resolved from where the package is installed, walking
  up nested `node_modules` as Node does.
- **pnpm:** `snapshots` (lockfile 9) or `packages` (5 to 8) `dependencies` and
  `optionalDependencies`. pnpm records what each resolved to, not the requested
  range, so these relationships have no `version`.
- **Yarn classic and Berry:** each entry's `dependencies` and
  `optionalDependencies` (Berry marks optional ones in `dependenciesMeta`)
  resolved through their descriptors.
- **Bun:** each entry's `dependencies` and `optionalDependencies`, resolved from
  where the package is installed (`is-even/is-odd/is-number`), walking up its
  install path as Bun does.

A package installed in several places (npm and Bun nesting, pnpm peer variants)
is one package per name and version; its dependencies come from the first place
it is installed, in lockfile order. Only packages a workspace reaches are
included.

A declaration the lockfile doesn't record (a stale lockfile, or an optional
dependency for another platform) has no `resolved` value and is listed in
`metadata.unresolved`, as is a missing non-optional transitive dependency
(`[<package ID>, kind, key]`); peer dependencies are not listed, because not
every manager locks them, and neither are optional dependencies a platform
skipped. A malformed or unsupported lockfile is an error.

## Sources

Each installed package records where the lockfile says it was fetched from, so a
comparison shows a package that moves to another registry, or to Git, even at
the same version:

- `source.kind`: `registry`, `git`, `tarball` (any other URL), `file` (a `file:`
  path) or `link` (`link:`, or Yarn's `portal:`). A workspace member is never an
  installed package, so there is no `workspace` kind.
- `source.host`: for a registry, a tarball or a Git repository, the origin it
  came from: its scheme and host, lowercased, and its port unless the scheme's
  default (`https://registry.npmjs.org`, `ssh://github.com`). Paths, queries,
  fragments, user names, passwords and tokens are never kept, so a private
  registry URL that embeds credentials doesn't leak into an extraction. Absent
  when it can't be known, as when a registry setting names an environment
  variable (`${NPM_REGISTRY}`).
- `sources`: every source, in the parsed lockfile's key order, when the copies
  of one package version installed in several places (npm and Bun nesting) came
  from different sources, so a change to a nested copy alone shows; absent when
  they agree.
- `integrity`: `{algorithm, fingerprint}` for the hash the lockfile records: the
  strongest of a Subresource Integrity string (`sha512`), or Yarn Berry's
  `checksum` under its cache key (`yarn-cache-10c0`), or, for an older Yarn
  classic entry without `integrity`, the SHA-1 in its `resolved` URL's fragment
  (as `sha1`, so it equals the same digest written `sha1-…`). The fingerprint is
  the first 16 hex digits (64 bits) of the SHA-256 of the hash, so the
  extraction never holds the hash itself, and making other contents with the
  same fingerprint takes about 2⁶⁴ tries. A comparison tells contents that
  changed at the same version by it. Copies that record different hashes share
  one fingerprint of them all (their algorithms joined, `sha1+sha512`), which a
  change to any copy changes.

Where a lockfile records a package's URL (npm's and Yarn classic's `resolved`,
pnpm's `tarball`, Bun's registry), that is its source; a URL whose path is a
registry's (`/<name>/-/<file>.tgz`) or whose origin is a configured registry is
a registry's, any other a tarball. npm fetches a registry URL in its lockfile
from the configured registry instead where `replace-registry-host` says to (by
default, a `registry.npmjs.org` URL), so such a package's host is the configured
registry's. pnpm and Yarn Berry never record a registry package's URL, Bun
records only a registry other than its default, and npm leaves `resolved` out
with `omit-lockfile-registry-resolved`: those packages come from the registry
the repository configures for their scope, or the default. The registry
settings, and nothing else, are read from `.npmrc` (`registry`,
`@scope:registry`, and npm's `replace-registry-host`) for npm, pnpm and Bun,
`pnpm-workspace.yaml`'s `registries` (either shape: registries keyed by URL with
the `scopes` routed to them, or scopes mapped to URLs with `default`) for pnpm,
which wins over `.npmrc`, `bunfig.toml` (`install.registry`, `install.scopes`)
for Bun, which wins over `.npmrc`, and `.yarnrc.yml` (`npmRegistryServer`,
`npmScopes`) for Yarn Berry. The defaults are `https://registry.npmjs.org`, and
`https://registry.yarnpkg.com` for Yarn. A configuration file that can't be
parsed leaves the registry unknown rather than failing. Settings outside the
repository (a user's `~/.npmrc`, environment variables) aren't read.

## Model

<!-- prettier-ignore -->
| Entity | `id` | `kind` | `data` |
|---|---|---|---|
| Workspace root | `workspace-root` | `package` | `workspaceMember: true`, `path` (`.`), `name` and `version` from its manifest; labelled with its name, or `(workspace root)` |
| Workspace member | `workspace:./<path>` | `package` | as above; labelled with its name, or its path when it has none |
| Installed package | `package:<name>`; when several versions are installed at once, the copy most packages depend on keeps it (the lowest version of those tied) and each other copy is `package:<name>@<line>`, so the copy already installed keeps its ID when another version appears | `external-package` | `name`: the package's name, whichever ID its version takes; `version`: the installed version |
| Unresolved package | `package:<name>` | `external-package` | `name` alone: no lockfile, or the lockfile doesn't record it |

An installed package also records where it was fetched from, `source`, and a
fingerprint of its hash, `integrity` (see [Sources](#sources)).

Each declaration in `dependencies`, `devDependencies`, `peerDependencies` or
`optionalDependencies` is a relationship of that kind from the declaring package
to the installed package, with ID
`dependency:["<declaring place>","<kind>","<key>"]` (`.` for the root and
`./<path>` for a member), labeled with the declared range. Each installed
package's own `dependencies` and `optionalDependencies` are relationships of
that kind from it, with ID `dependency:["<package ID>","<kind>","<key>"]`,
labeled with the locked range (none for pnpm), and the lockfile as evidence.
They carry no `resolved` value: the installed package's version is its own data,
so a transitive relationship changes only when the requested range does.

A workspace package's evidence is its manifest at the line of its `name`, and a
declared dependency's is the declaring manifest at the line of its key, so a
structural rule's violation lands on that line of a pull request's diff. Lines
are evidence only, which the default comparator ignores: a key that moves within
its manifest changes nothing.

<!-- prettier-ignore -->
| `data` field | Meaning |
|---|---|
| `type` | The dependency kind. |
| `version` | The declared range, exactly as written (`^1.2.0`, `workspace:^`, `npm:is-number@^6.0.0`); absent for pnpm's transitive relationships. |
| `resolved` | The locked version, or the linked workspace package's version (declarations only). |
| `alias` | The installed name, when an alias installs a package under another name: `npm:<name>@<range>`, or pnpm's and Bun's `workspace:<name>@<range>`. |

Identities never contain versions, so an upgrade changes data rather than
identity and compares as a modification. When a name is installed at several
versions at once (`is-number` 3, 6 and 7), each ID adds the semver-compatible
line the versions unify within (`@3`, `@6`, `@0.4`, `@0.0.3`), or the full
version if two share a line; an upgrade within a line is still one modified
package. An `npm:` alias points at the real package
(`"number-check": "npm:is-number@^6"` targets `package:is-number`). A
`workspace:` dependency must name a workspace package. pnpm and Bun also accept
a **workspace alias**, `workspace:<name>@<range>`, which installs the workspace
package `<name>` under the dependency's key: `"app": "workspace:@scope/app@*"`
points at the member named `@scope/app`, with `alias: "app"`. It is split as
pnpm splits it: the name, scoped or not, runs to the first `@` after its first
character, and the range after it may be `*`, `^`, `~`, empty, a version or a
range. Without the `@<range>` it is no alias (`"app": "workspace:@scope/app"` is
an error in pnpm and Bun too), and neither is a path (`workspace:../app`). Yarn
and npm refuse workspace aliases, so with them the dependency's key must name a
workspace package. A workspace alias naming no workspace package is an error
that names the missing package and says why.

A workspace package is identified by its place in the workspace, never its name:
the root is `workspace-root` and each member `workspace:./<path>`, its directory
relative to the workspace root (a package name never starts with `.`, so it
can't be mistaken for one), and the relationships it declares name it the same
way. A package renamed in place is therefore modified rather than removed and
added, and a name another package takes, by a rename or a copy, never changes
any other package's identity. Moving a package to another directory changes its
identity: a comparison across the move shows it removed from its old place and
added at the new one.

Names still resolve dependencies: a dependency on a name, or a `workspace:` link
to it, points at the member with that name, or at the root when no member has
it. **Members sharing a name** (pnpm allows it, for packages that aren't
published, such as test fixtures) are listed in `metadata.limitations`, and a
dependency on the name points at the member the lockfile links, or the package
it installs from a registry; without either, as pnpm picks one: the member whose
version the range names, else the highest version for any version
(`workspace:*`), else the first by directory. npm, Yarn and Bun refuse such a
workspace, so with them two members with one name are an error naming both
manifests.

`metadata` records the `packageManager`, the `lockfile` path and its
`lockfileVersion`. Entities and relationships are sorted by ID, so the same
revision always produces the same extraction.

## Extending

Teams record conventions in their packages' manifests that package managers
ignore: an architectural layer, an owning team, a deployment unit, under a key
of their own. The built-in draws each workspace package from what package
managers read, so those don't show. Add the convention as a pass of your own
after `graph`, over the [`node-workspace`](../node-workspace/README.md)
library's default composition: `Dependencies::package` is the workspace package
an entity is drawn from, its manifest included. The extension is a custom
extractor: a small Rust program that runs the library's `main` with the default
composition and your pass. Every package and dependency keeps its ID:

```rust
use projections_extractor_node_workspace::{PASS_GRAPH, Pass, defaults};
use serde_json::json;

fn main() -> std::process::ExitCode {
    let layers = Pass::new("layers", |dependencies| {
        let mut layers = Vec::new();
        for entity in &dependencies.entities {
            let Some(id) = entity["id"].as_str() else { continue };
            if let Some(layer) = dependencies.package(id).and_then(|package| package.manifest["shop"]["layer"].as_str()) {
                layers.push((id.to_owned(), layer.to_owned()));
            }
        }
        for (id, layer) in layers {
            if let Some(entity) = dependencies.entities.iter_mut().find(|entity| entity["id"] == id.as_str()) {
                entity["data"]["layer"] = json!(layer);
            }
        }
        Ok(())
    });
    projections_extractor_node_workspace::main(defaults().after(PASS_GRAPH, [layers]))
}
```

```json
{
  "id": "dependencies",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/dependencies/Cargo.toml"],
    "sources": ["tools/dependencies"]
  },
  "renderer": "dependencies"
}
```

The [`node-workspace` README](../node-workspace/README.md) describes the core
(`Dependencies`, its `Workspace` and `Package`s, and `package`), the passes, and
the example its extension conformance test runs.

## Tests

`tests/fixtures/{npm,pnpm,yarn-classic,yarn-berry}` hold one workspace — a
negated pattern, a `**` pattern, an `npm:` alias, `workspace:` links (pnpm and
Berry), and every dependency kind — with the lockfile written by npm 11, pnpm
11, Yarn 1.22 and Yarn 4.9. `tests/managers.rs` compares each with its golden
`<manager>.expected.json` and checks that every manager reports the same graph,
apart from the documented Yarn differences. It also prepends a pnpm 11 boot
document to the pnpm lockfile, and `tests/fixtures/pnpm-catalog` holds a
synthetic two-document pnpm 12 lockfile with `catalog:` specifiers and registry
revisions. `tests/fixtures/{pnpm,bun}-workspace-alias` hold one workspace with
every workspace alias form in every dependency kind, locked by pnpm 11 and Bun
1.4; the tests read each with its lockfile and without it. `tests/output.rs`
pins the extraction, or the failure, for every fixture under each package
manager, a nested root, a revision without the workspace and the inputs and
lockfiles that fail, byte for byte, in `tests/fixtures/goldens`. `src/lib.rs` is
the descriptor and the [`node-workspace`](../node-workspace/README.md) library's
default composition (`workspace`, `lockfile`, `graph`), whose modules are the
parts this README describes. Regenerate the golden files with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-workspace-dependencies`.
