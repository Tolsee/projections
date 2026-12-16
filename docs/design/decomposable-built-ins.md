# Decomposable built-ins

Status: **decided; enforced.** Every built-in extractor and renderer is
decomposable, and `npm run check:built-ins` (part of `tools check --fast`)
checks it. Built-ins written before the rule are listed in
[`.built-ins/`](../../.built-ins/) under `pending`, a list that only shrinks;
[the appendix](#appendix-migration-plan) is the plan for emptying it.

## The rule

**Built-ins are decomposable.** Every built-in extractor, and every built-in
renderer, is a thin, documented composition of public, strongly typed utilities.
A team can use a built-in as it is, or compose the same utilities with a small
amount of its own code to encode its house conventions on top of a
general-purpose framework. Doing that is clean and supported:

- no forking, vendoring or patching the built-in;
- no swapping helper binaries (a prebuilt helper is for running a built-in
  without `go run`, never for changing what it extracts);
- no environment variables, monkey-patching or other hacks.

The extension is ordinary typed code that is easy to read. It runs under the
same trust rules as a custom extractor, keeps the built-in's identity,
determinism and caching guarantees (its source is part of the cache key), and
picks up fixes to the core automatically, because it composes the core rather
than copying it.

Declarative configuration, such as `go-request-flows`' `inputs.flagChecks`, is
only sugar over the same utilities for the commonest cases: it builds a pass
that a team could write itself, never a separate mechanism. Static configuration
can't express real conventions, so it is never the only way in.

The rule applies to every integration from now on, community contributions
included.

## Why

A built-in encodes what a framework means in general: what a route is in chi,
what an Entity Framework model is, which call writes to Redis. A team's code
also follows conventions the framework knows nothing about, and those
conventions are often where a change's real meaning is.

Here is an example. A large Go service registers its HTTP routes in the normal
way, so `go-request-flows` draws them. Its agent tools are different: each tool
is a string constant, and what a tool can do is decided by which predicate's
`switch` lists that constant (a read-only list, or one of the lists of writes),
and by a `switch` on the call's name that dispatches it. A pull request that
moves one constant from the read-only list to the two write lists changes what
that tool can do, and that's exactly what a reviewer needs to see. No call
changed, though, so a call-graph extractor can't tell, and no list of function
names in an input could describe the convention well.

Before this rule, the team had two choices:

1. Configure the built-in, which can't express the convention.
2. Write its own extractor from scratch. This team wrote one in about 4,300
   lines that re-parses the module without type information, re-implements call
   resolution, and drifts from every fix the built-in gets.

With the rule, the convention is a typed pass of 50 to 150 lines on top of the
built-in's core. It reads facts the core already gathered (which constants each
function's `case` lists and `==` tests name, and what each case calls), adds the
tools as entry points with their capabilities, and lets the built-in's own reach
analysis draw everything else.

The repository already holds that
[first-party extractors, comparators, and renderers use the same public SDKs as third parties](../../CONTRIBUTING.md#invariants).
Decomposable built-ins extend the same idea from the SDKs to the built-ins
themselves.

## Anatomy of a decomposable built-in

The proposed [extractor pass contract](extractor-passes.md) defines the shared
model, family APIs and conformance expectations.

```text
┌──────────────────────── public library (typed, documented) ───────────────────────┐
│ core utilities      load the program, call graph, routes, sinks, convention facts │
│ composable passes   entry points · reach · capabilities · folds · detail          │
│ default composition Default(options) → the ordered passes                         │
│ extension point     Main(compose) / Passes.Before/After/Replace, Pass type        │
└───────────────────────────────────────────────────────────────────────────────────┘
        ▲                                                   ▲
        │ the built-in: Main(Default)                       │ a team's extractor:
        │ (a few lines, plus the runner that                │ Main(Default + its pass)
        │  starts it with the project's toolchain)          │ (custom extractor, its own source)
```

**Core utilities** do the work that needs care and that every variation shares:
load and type-check the program, resolve calls, find routes, recognize sinks.
They return typed facts and never decide what a projection draws. A core also
exposes the **convention facts** that teams usually encode conventions in,
gathered in the same pass over the syntax, so an extension never parses again.
In Go, these are constants in `switch`/`case` lists and `==` tests, map and
table membership, and struct-field assignments.

**Composable passes** each turn facts into part of the extraction: entry points
(routes, by default), reach (what each entry point's functions call),
capabilities (reads, writes and calls of sinks), folds (a function with one
caller drawn inside it) and detail (functions or packages). A pass is a typed
value with a stable name, so a composition can put a pass before or after a
named one, or replace or remove one.

**The default composition** is the built-in: an ordered list of passes built
from its inputs. The built-in's own code (its entry) is that composition plus
whatever runs it (for a built-in written in another language than Rust, the Rust
crate that starts the program with the project's toolchain). It imports only the
public library and the public SDKs. If the built-in needs something the library
doesn't offer, that's a sign the library is missing a utility, so add the
utility there.

**The extension point** is the same entry the built-in uses. A team writes a
custom extractor that calls it with the default composition plus its own passes.
Here is a Go sketch:

```go
func main() {
	requestflows.Main(func(options requestflows.Options) requestflows.Passes {
		return requestflows.Default(options).Before(requestflows.PassReach, toolsPass())
	})
}
```

### Identity, caching and trust

An extension is a custom extractor (see the
[extractor contract](../contracts/extractors.md)), so it keeps the guarantees
custom extractors already have:

- **Trust.** It is repository code, so it runs only with `--trust`, like any
  command extractor and like a built-in that runs the project's toolchain.
- **Identity.** It writes the same schema and the same item IDs as the built-in,
  because the default passes write them. Items a pass adds use an ID prefix of
  their own (`tool:` beside the built-in's `route:` and `func:`), so they never
  collide with the built-in's items. A comparison between an extension's
  extraction and the built-in's matches every item they share.
- **Caching and determinism.** The definition names the extension's source in
  `extractor.sources`, so a change to the pass changes the definition digest,
  and the [extraction cache](../runner/caches.md#extraction-cache) never serves
  an extraction from older code. The library's version is pinned in the
  extension's module (`go.mod`, `package.json`, `Cargo.toml`), so an upgrade is
  a change to a declared source too. The built-in's passes are deterministic,
  and a pass that reads only the facts it is given stays deterministic.
- **Fixes.** An extension composes the library rather than copying it, so
  upgrading the library brings every fix to the core and to the default passes.

## What the check enforces

[`.built-ins/`](../../.built-ins/) has one file per built-in, named
`.built-ins/<extractors|renderers>/<id>.yaml`. Each file declares exactly its
own built-in, either under `decomposed` or `pending`. For example,
`.built-ins/extractors/go-request-flows.yaml` declares the decomposed built-in's
parts, with paths relative to the repository root:

```yaml
decomposed:
  extractors/<id>:
    library: [packages/extractors/sdk-go/<package>] # Go packages, Rust crates or @githubnext/projections-sdk exports
    entry: # the built-in's own code
      - packages/extractors/<id>/src/lib.rs
      - packages/extractors/sdk-go/cmd/<id>/main.go
    runtime: [packages/extractors/go-support] # Rust crates that only start the program
    composition: <package>.Default # the default composition an extension builds on
    conformance: packages/extractors/sdk-go/<package>/extend_test.go
pending: []
```

`npm run check:built-ins` checks each built-in, meaning each extractor the
catalog registers and each renderer the Inspector bundles:

1. **A public library.** It must be a Go package in a module that `go get`
   resolves from this repository (never `internal` or `main`), with exported
   names. It can also be a Rust library crate with crate documentation, or an
   export of `@githubnext/projections-sdk`.
2. **An entry that uses only the public API.** The entry can import only from
   its library, the public SDKs and, for Rust, its declared runtime crates. It
   can't depend on any other first-party crate, declare private Rust modules, or
   use any name declared beside it in its Go package. A relative TypeScript
   import must stay inside the entry. An entry file has at most 300 lines of
   code, not counting tests. The check reads Go, Rust, TypeScript and
   JavaScript; teach it a language before you declare an entry written in it.
3. **An extension conformance test.** It's a test that uses the library, as an
   extension would, to compose a convention of its own on top of the default
   composition without changing the built-in. A test case must use the
   composition, or call a function of the same file that does, and name it
   through the library's import (an alias or a namespace is fine). A mention in
   a comment, a string, an unused helper, a skipped or ignored test or a Go
   example without an output comment doesn't count.
4. **A README with an `## Extending` section**, which says how to compose a
   convention on top and links to a working example.

Every built-in is either declared or pending. The `pending` list is a ratchet:

- A pending built-in that's now declared must be removed from the list.
- A pending entry that isn't a built-in fails.
- An entry that isn't in the base revision's list fails, so the list never
  grows. A new built-in is decomposable from its first pull request.

## Checklist for a new or changed built-in

- [ ] The core utilities (loading, parsing, resolution and convention facts) are
      a public, typed library in a package that users can install: the Go SDK
      module, a Rust crate, or an export of `@githubnext/projections-sdk`.
- [ ] Each step that shapes the extraction or view is a named pass that an
      extension can put another pass before or after, or replace.
- [ ] The built-in is the default composition of those passes; its entry imports
      only the library and the public SDKs.
- [ ] Any declarative input is sugar that builds one of the passes.
- [ ] Items an extension adds can't collide with the built-in's: the built-in's
      ID prefixes are documented.
- [ ] A conformance test composes a sample convention pass on top of the default
      composition, through the library alone.
- [ ] The README has an `## Extending` section with a complete example.
- [ ] Its file in `.built-ins/` declares it (never under `pending`).
- [ ] Refactoring an existing built-in leaves its extractions unchanged: compare
      the extraction documents for its fixtures before and after, and explain
      each difference in the changelog.

## Alternatives

- **More inputs.** Every convention becomes an input (`flagChecks`,
  `toolPredicates`, …). Inputs can't express "which predicate's case list holds
  this constant decides the capability" without becoming a small language, and
  each new convention waits for a release. We keep inputs, but only as sugar.
- **Plugins loaded by the built-in.** The built-in could compile a team's code
  into itself (a Go package path in an input). This would make the built-in run
  repository code that its trust rule doesn't describe, and couple its build to
  the team's module graph. A custom extractor that composes the library gets the
  same result under rules that already exist.
- **Composition through upstream extractions.** A custom extractor can already
  [build on built-in extractions](extractor-composition.md), which is the right
  tool for adding facts to finished items. A convention that changes what the
  built-in reaches (new entry points that it then follows through the call
  graph) needs the built-in's facts before they are drawn.

## Appendix: migration plan

The inventory covers 45 registered extractors and 11 bundled renderers, all
pending when the rule was introduced. Effort is S (less than a day), M (one to
three days) or L (more than three days), as estimated then. Which built-ins are
composable now is the `.built-ins` registry's to say, not this table's:
`npm run check:built-ins` reports it. None of the renderers meets the rule yet.
Each one builds on the public kit, but its own model, layout and views are
private (each package exports only its `dist/` bundle), so a team can't reuse
the `graph` renderer's architecture layout without forking it.

### Inventory

<!-- Per-built-in entries (a built-in's library, its status) belong in .built-ins and the built-in's README, not here. -->

| Built-in                     | Implementation, shared support             | Core utilities → passes                                                                                       | Effort |
| ---------------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------- | ------ |
| `go-request-flows`           | Rust runner + Go (`go-support` helper)     | loader, call graph, routes, sinks, convention facts → entry points, reach, capabilities, flags, folds, detail | pilot  |
| `go-public-api`              | Rust runner + Go (`go-support` helper)     | loader (shared with the pilot), exported-symbol model → packages, declarations, methods, fields               | M      |
| `go-orm-schema`              | Rust (reads Go source without Go)          | Go lexer, struct-tag reader, model, ORM naming → files, models, entities                                      | L      |
| `go-dependencies`            | Rust                                       | `go.mod` model → requirements, replacements, graph                                                            | S      |
| `dotnet-public-api`          | Rust runner + .NET (`dotnet-support`)      | project/assembly loader, API model → visibility, symbols                                                      | M      |
| `dotnet-di`                  | Rust runner + .NET (`dotnet-support`)      | loader, registration model → registrations, service graph                                                     | M      |
| `efcore-schema`              | Rust runner + .NET (`dotnet-support`)      | loader, EF model → entities, keys, relations                                                                  | M      |
| `nuget-dependencies`         | Rust (+ `dotnet` when restoring)           | restore/assets reader, package graph → assets, graph, limitations                                             | M      |
| `typescript-public-api`      | Rust runner + Node (`typescript-support`)  | program loader, declaration model → exports, symbols                                                          | M      |
| `effect-di`                  | Rust runner + Node (`typescript-support`)  | loader, layer model → services, provisions, layers                                                            | M      |
| `nestjs-di`                  | Rust runner + Node (`typescript-support`)  | container loader, registration model → modules, registrations, dependencies                                   | M      |
| `bundler-dependencies`       | Rust (`ruby-support`)                      | `Gemfile.lock`/gemspec readers → graph, sources                                                               | M      |
| `rails-schema`               | Rust (`ruby-support`)                      | Ruby reader, SQL reader, schema model, schema DSL → files, schemas, entities                                  | L      |
| `rails-routes`               | Rust (`ruby-support`)                      | Ruby reader, mapper/resource/scope model, routing DSL → files, evaluate, entities                             | L      |
| `mix-dependencies`           | Rust (`elixir-support`)                    | term/manifest readers → apps, dependencies                                                                    | M      |
| `phoenix-routes`             | Rust (`elixir-support`)                    | Elixir reader, router model, router DSL → files, evaluate, entities                                           | M      |
| `ecto-schema`                | Rust (`elixir-support`)                    | Elixir reader, schema and migration model, schema DSL → files, schemas, migrations, entities                  | L      |
| `swift-public-api`           | Rust (`swift-support`)                     | symbol-graph model → graphs, declarations                                                                     | M      |
| `swift-package-dependencies` | Rust (`swift-support`)                     | manifest and pin readers → graph                                                                              | M      |
| `xcode-modules`              | Rust (`swift-support`)                     | project, target, plist and pin readers → targets, packages, modules                                           | L      |
| `python-public-api`          | Rust runner + Python helper                | module layout, `ast` reader → modules, symbols                                                                | L      |
| `django-schema`              | Rust runner + Python (the project's)       | model loader, schema model → apps, models, fields                                                             | M      |
| `django-migrations`          | Rust (reads migrations without Python)     | operation reader, state model → replay, schema                                                                | L      |
| `python-dependencies`        | Rust                                       | `pyproject` and lockfile readers, version model → graph                                                       | L      |
| `spring-di`                  | Rust runner + Java helper                  | bean model, convention facts (annotations) → select, registrations, dependencies, metadata                    | L      |
| `jpa-schema`                 | Rust (reads Java/Kotlin without a JDK)     | lexer, annotation model, naming → entities, relations                                                         | L      |
| `rust-public-api`            | Rust (rustdoc JSON)                        | Cargo loader, rustdoc model → targets, items                                                                  | L      |
| `cargo-dependencies`         | Rust                                       | Cargo metadata and lockfile model → members, edges                                                            | M      |
| `workspace-dependencies`     | Rust                                       | workspace, manifest and lockfile readers → workspaces, versions, edges                                        | L      |
| `composer-dependencies`      | Rust                                       | manifest, lockfile, constraint model → resolve, graph                                                         | L      |
| `terraform-infrastructure`   | Rust (+ `terraform` when planning)         | plan and module model, references, sensitivity → resources, references                                        | L      |
| `terraform-modules`          | Rust                                       | HCL expressions, values, references → modules, graph                                                          | L      |
| `azure-what-if`              | Rust (+ `az` when running)                 | payload and resource-ID model → resources, references                                                         | M      |
| `kubernetes-resources`       | Rust                                       | manifest and object model → namespaces, networking, workloads, scaling, access                                | done   |
| `aspire-app-model`           | Rust                                       | lexer, parser, MSBuild reader → resources, references                                                         | L      |
| `github-actions-jobs`        | Rust                                       | workflow and job model, expression and matrix evaluation → jobs, needs, services                              | M      |
| `github-agentic-workflows`   | Rust                                       | document and import model, capability and trigger model → workflows, capabilities                             | L      |
| `tetragon-policies`          | Rust (+ `helm`/`kustomize` when rendering) | CRD and policy model, selectors → hooks, scopes, enrichment                                                   | L      |
| `openapi-spec`               | Rust                                       | document, schema and reference model → extensions, operations, shared, schemas, security                      | L      |
| `openrewrite-data-tables`    | Rust                                       | CSV and table readers, run model → recipes, changes                                                           | L      |
| `prisma-schema`              | Rust                                       | parser, model → models, relations                                                                             | M      |
| `scip-file-references`       | Rust (+ the project's indexer)             | SCIP index reader → files, references                                                                         | M      |
| `code-statistics`            | Rust                                       | file classifier, counters → aggregate                                                                         | S      |
| `repository-map`             | Rust                                       | file inventory, path classifier → groups                                                                      | S      |
| `command-output`             | Rust                                       | command runner, output parsers → items                                                                        | S      |
| `renderer-scenarios`         | Rust                                       | scenario loader → fixtures (development input; low extension value)                                           | S      |
| `graph`                      | TypeScript renderer on the kit             | fact graph, collapse and fold, architecture and dependency layouts → views                                    | L      |
| `api`                        | TypeScript renderer on the kit             | API model, signatures, compatibility → sections, views                                                        | L      |
| `database`                   | TypeScript renderer on the kit             | schema diff model, layout plan, link geometry → views                                                         | L      |
| `dependency-injection`       | TypeScript renderer on the kit             | registration model, grouping and layout → cards                                                               | L      |
| `github-actions`             | TypeScript renderer on the kit             | job graph, matrix and order layout → views                                                                    | L      |
| `file-packing`               | TypeScript renderer on the kit             | hierarchy model, packing and arrangement → transitions                                                        | M      |
| `code-statistics` (renderer) | TypeScript renderer on the kit             | series and timeline model → charts, tables                                                                    | M      |
| `runtime-policy`             | TypeScript renderer on the kit             | policy model, placement and lanes → tables, chips                                                             | M      |
| `agentic-workflows`          | TypeScript renderer on the kit             | workflow model, sections, matrix layout → cards                                                               | M      |
| `text-diff`                  | TypeScript renderer on the kit             | diff, rows and folding → view                                                                                 | M      |
| `gallery`                    | TypeScript renderer on the kit             | scenario nesting → frames (development surface; low extension value)                                          | S      |

### Waves

Each wave starts with the shared support package, so that its siblings reuse the
core instead of each inventing one. The waves are the plan; progress is the
`.built-ins` registry, and each composable built-in's README says under
`## Extending` which library it is composed from and what a team extends there.

<!-- Per-built-in entries (a built-in's library, its status) belong in .built-ins and the built-in's README, not here. -->

1. **Go.** This wave was piloted on `go-request-flows`, whose core is in the Go
   SDK module, and `go-public-api` shares its loader. `go-dependencies` reads
   `go.mod` itself and `go-orm-schema` reads Go source itself, both without a
   toolchain, so their cores become Rust library crates instead.
2. **TypeScript helpers and the renderer kit.** `typescript-support` becomes a
   public typed loader exported from `@githubnext/projections-sdk`, and
   `typescript-public-api`, `effect-di` and `nestjs-di` become passes on top of
   it, on the SDK's pass primitives. In parallel, the smallest renderers
   (`text-diff`, `runtime-policy`, `file-packing`) export their models and
   layouts through the SDK. This proves the pattern for renderers before `graph`
   does it.
3. **.NET.** `dotnet-support` becomes a published, typed library for the helper,
   with `dotnet-public-api`, `dotnet-di` and `efcore-schema` as compositions,
   then `nuget-dependencies`.
4. **Ruby and Elixir readers.** `ruby-support` and `elixir-support` become
   public Rust crates, followed by `rails-routes`, `rails-schema` and
   `bundler-dependencies`, then `phoenix-routes`, `ecto-schema` and
   `mix-dependencies`. Routes come first because conventions matter most there
   (house route helpers and scopes).
5. **Large renderers.** `graph` (architecture and dependency layouts), `api`,
   `database`, `dependency-injection` and `github-actions` move their models and
   passes into SDK exports.
6. **Standalone Rust readers.** `openapi-spec`, `jpa-schema`, `spring-di`,
   `aspire-app-model`, `terraform-*`, `composer-dependencies`,
   `python-dependencies`, `django-*`, `python-public-api`, the Swift trio,
   `rust-public-api`, `workspace-dependencies`, `cargo-dependencies` and the
   rest. Each gets its parser and model published as a library crate with a
   default composition. Do the ones teams extend most often first: OpenAPI, JPA,
   Spring and Terraform.
7. **Small and development-only built-ins.** `code-statistics`,
   `repository-map`, `command-output`, `renderer-scenarios` and `gallery` come
   last because they have little to extend.

### Path dispatch and method scopes (landed)

The `go-request-flows` pilot expressed a large Go service's tools, events,
commands, background loops and systems in passes of a few lines each. One
convention it couldn't express at first is hand-written path dispatch: routes
that a handler serves by testing path segments rather than by registering them.

```go
func (h *Handler) shop(w http.ResponseWriter, r *http.Request) {
	path := strings.Split(strings.TrimPrefix(r.URL.Path, "/shop/"), "/")
	switch {
	case len(path) == 2 && path[0] == "stores":
		h.store(w, r, path[1])
	case len(path) >= 3 && path[0] == "stores" && path[2] == "orders":
		h.orders(w, r, path[1], path[2:])
	}
}

func (h *Handler) orders(w http.ResponseWriter, r *http.Request, store string, path []string) {
	if len(path) == 2 && path[1] == "refund" {
		h.refund(w, r, store) // POST /shop/stores/{}/orders/refund
	}
}
```

Each branch is a route: `/shop/stores/{}`, and `orders` refines
`/shop/stores/{}/orders/…` with the segments it tests in the slice it was given.
`requestflows` now has the facts this needs, and utilities built on them:

- **Branches.** Each `if` body and `case` with its conditions read structurally
  (comparisons with constants of a value, an element at a constant index such as
  `path[0]`, or a length; `||` alternatives; anything else an opaque term with
  the functions it calls), the branch it's inside, its sibling cases and the
  earlier branches that return before it.
- **Calls.** Each call of a module function with its branch and the arguments
  that are a variable or a slice of one (`path[2:]` is the caller's `path` from
  index 2), mapped to the callee's parameters.
- **Records.** Each struct literal in a table, field by field, so a table of
  public routes names its rows.
- **`Analysis.PathRoutes`** reads a path dispatcher's routes, following the
  segments it hands on through any number of dispatchers.
- **`Facts.ForMethod`** scopes reach to one request method, and
  `BoundaryReachFor` gives each entry point its own `Classify`, so a `GET` route
  doesn't take on what its handler does only for `PUT`.

On the service, a convention pass of about 120 lines on top of these finds every
API route the service's own 580-line route extractor finds, several under more
exact names.

### Functions injected as fields (landed)

Reach follows calls. One convention it couldn't see at first is a function
injected into a struct field and handed on rather than called:

```go
type Service struct {
	audit func(ctx context.Context, event string) error // set to the audit log at startup
}

func (s *Service) queue() *jobs.Queue {
	return jobs.NewQueue(s.db).OnDone(s.audit) // the queue calls it later
}
```

The module never calls `s.audit`, yet every job the queue finishes writes the
audit log. The core already counted naming a declared function
(`OnDone(s.flush)`) as reaching it, and it kept every function the module stores
in a function-typed field, variable or parameter. Now handing such a holder on,
as a call's argument or a struct literal's field value, also reaches every
function stored there. That works however the field was set: directly, from a
constructor's argument, or from another field. It also works when the component
it's handed to is a boundary that reach doesn't follow, such as a client a
convention's `Classify` crosses. `queue` then reaches the audit log, and so does
every route that calls `queue`. The built-in's own output is unchanged on its
fixtures.
