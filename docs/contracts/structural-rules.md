# Structural rules

Structural verification checks the shape a system assembles into. A projection's
**rules** judge one extraction, never a comparison or a change: each rule is
true or false of one revision. The projection step **enforces** them, and what
enforcement finds are **violations**. A rule's **enforcement level** says what a
violation does: a `required` rule fails the step, and an `advisory` rule reports
it without failing. An **exception** records a known violation, with a reason,
so that it is reported without failing the step.

This page specifies the three documents involved:

| Document     | File                                       | Format                     | Schema                                                                        |
| ------------ | ------------------------------------------ | -------------------------- | ----------------------------------------------------------------------------- |
| Rules file   | `.github/projections/<id>/rules.yaml`      | `projections.rules`        | [`rules/v0.json`](../../packages/schemas/schemas/rules/v0.json)               |
| Rule tests   | `.github/projections/<id>/rules.test.yaml` | `projections.rule-tests`   | [`rule-tests/v0.json`](../../packages/schemas/schemas/rule-tests/v0.json)     |
| Verification | `verifications/<id>.json` in a CI artifact | `projections.verification` | [`verification/v0.json`](../../packages/schemas/schemas/verification/v0.json) |

[Structural verification](../guides/structural-verification.md) is the guide:
writing a first rule, running it locally and enforcing it in CI. The design and
its reasoning are in the
[structural verification proposal](../design/proposals/verification-proposal.md).

## Rules files

A rules file, `rules.yaml` (or `rules.yml`), sits in the
[projection's folder](definitions.md#a-projections-folder) beside the
`projection.json` it belongs to. (The deprecated flat layout names it for the
projection instead: `<id>.rules.yaml` beside `<id>.json`.) It is read from the
same commit as the extraction it judges, so a pull request that loosens a rule
or adds an exception changes a file reviewers see. It is written in the same
YAML subset as comparator files: no anchors, aliases or tags, so named selectors
and tables are the only shared definitions.

```yaml
format: projections.rules
version: 0
recorded-with: {extractor: cargo-dependencies, version: '2'} # optional: what the exceptions were recorded against
tokens: {estimator: 1, family: claude} # optional: the token estimator tokens() uses
selectors: # optional: named sets of entities and relationships
  entities: {}
  relationships: {}
tables: {} # optional: named data tables
rules: [] # the rules, each with its exceptions
```

`tokens` names a token estimator version, which never changes, and optionally a
family (`typical` when omitted), so a rule such as "tool definitions stay under
25,000 tokens" judges the same text the same way in every release:

```yaml
tokens: {estimator: 1, family: claude}
rules:
  - id: small-tool-definitions
    description: The default tool definitions stay under 25,000 tokens.
    enforcement: required
    must:
      select: {kind: tool}
      expression: tokens(item.data.definition) <= 25000
      message: >-
        prose.code(item.id) + ' is ' + prose.number(tokens(item.data.definition)) + ' tokens'
```

Every key is known, and every reference to a selector, table or column must
resolve; anything else is an error that names its line and column. Each CEL
expression is parsed when the file loads, and every variable and function it
names is checked.

### Field paths

A field path names a field of an item, written from the item: `id`, `kind`, or
`data.` followed by the field's name, with one more `.name` step for each nested
object, such as `data.capabilityModules.jsonValue`.

### Selectors

A selector names a set of entities or relationships once, with a `description`.
A rule refers to a declared selector by name, or writes one inline. Selector
names are unique across entities and relationships.

An **entity selector** matches an entity when every field it gives matches:

| Field   | Matches                                                                           |
| ------- | --------------------------------------------------------------------------------- |
| `kind`  | The entity's kind, exactly; a list matches any of its kinds.                      |
| `name`  | `data.name`, by glob; a list matches any of its globs.                            |
| `path`  | `data.path`, by glob; a list matches any of its globs.                            |
| `id`    | The entity's ID, by glob; a list matches any of its globs.                        |
| `data`  | Each named top-level `data` field: a string by glob, a number or Boolean exactly. |
| `in`    | An entity the named selector also matches.                                        |
| `not`   | An entity the given selector (a name or an inline selector) does **not** match.   |
| `where` | A CEL predicate over `item`.                                                      |

A **relationship selector** takes `kind`, `data`, `in`, `not` and `where` (over
`item`, `from` and `to`). A **relationship selection** chooses relationships by
their ends and themselves: `from` and `to` are entity selectors for the source
and the target, and `via` is a relationship selector; each is optional and
matches anything when absent.

- Globs have two wildcards only: `*` matches any characters except `/`, and `**`
  any characters including `/`.
- A selector field compared with a `data` field holding a list or an object is
  an error: judge list fields with `values` or `where`.
- `in` and `not` compose selectors; a selector may not include or exclude itself
  through them.
- Selectors match names, not encoded IDs, wherever the extractor records a
  `data.name` (`workspace-dependencies` and `cargo-dependencies` do).

The verification document reports how many items each named selector matched,
and each glob in it that matched nothing, since a selector that matches nothing
makes every rule over it pass vacuously.

### Tables

A table is plain data a reviewer scans row by row:

```yaml
tables:
  layers:
    description: The npm workspaces' layering, bottom to top.
    key: data.path
    precedence: first
    columns: [production, development]
    rows:
      - {key: packages/renderers/sdk, production: [packages/schemas]}
      - {key: 'packages/renderers/*', production: [packages/schemas, packages/renderers/sdk]}
```

`key` is the field path rows match on, and each row's `key` is a glob over it;
every value in a column is a glob over the same field. Two rows that one value
could match are an error, unless the table declares `precedence: first`, in
which case the first matching row applies. A row an earlier row covers entirely
can never apply, and is an error even then.

A rule reads a table through a **lookup**, which says which columns it reads and
what a missing row means:

```yaml
to: {table: layers, columns: [production], missing: violation}
```

`missing: violation` makes an entity with no row one violation of the rule;
`missing: skip` puts it outside the rule. There is no default. In CEL,
`tables.<name>.row(entity)` returns the entity's row as an optional value.

### Rules

Every rule has an `id` (lowercase letters, digits and hyphens), a `description`,
an `enforcement` level (`required` or `advisory`), exactly one body and optional
`exceptions`.

| Body         | Selects                              | Says                                                          |
| ------------ | ------------------------------------ | ------------------------------------------------------------- |
| `never`      | a relationship selection             | No selected relationship exists, or no path of them.          |
| `only`       | a relationship selection             | Every relationship in scope matches one of the allowed forms. |
| `values`     | entities                             | A list field contains none of, or only, the listed values.    |
| `must`       | entities or a relationship selection | A CEL expression holds for each selected item.                |
| `no-cycles`  | a relationship selection             | The selected relationships form no cycle.                     |
| `same-value` | entities                             | The selected entities agree on one value of a field.          |

- **`never`** takes `select` and `reach`. `reach: direct` makes each selected
  relationship a violation; `reach: transitive` makes each path from a `from`
  entity to a `to` entity through relationships `via` selects a violation, with
  the shortest path as evidence.
- **`only`** takes `scope`, the relationships it judges, and `allow`, the forms
  a judged relationship may take: each entry gives `to` (an entity selector or a
  lookup, whose row is the source's) and `via`, and matches a relationship that
  satisfies every part it gives. With a lookup, every entity the scope's `from`
  selects is looked up, including one with no relationships in scope.
- **`values`** takes `select`, `field` and either `none-of` or `subset-of`. Each
  offending value is one violation; an absent field is an empty list.
- **`must`** takes `select`, `expression` and `message`, both CEL. Each item is
  `item`; for a relationship, `from` and `to` are its ends. `entity(id)` looks
  up any entity (`null` when there is none), `prose.code` and `prose.escape`
  format messages as comparator messages do, and `prose.number(n)` writes a
  number with its digits grouped (`25,000`). `tokens(text)` estimates how many
  tokens a model counts in a text, as an integer, and `tokens(text, family)`
  estimates for another family, with the token estimator the file's `tokens`
  names (see [token estimates](../design/token-estimates.md)). Its version never
  changes, so neither does a judgement that depends on it; a file without
  `tokens` can't call `tokens()`. Many extractors leave out a `data` field whose
  list or object is empty (`openapi-spec`'s `attributes` and `tags`, say), and
  reading an absent field is an error ("No such key"), not `false`: read one
  that may be absent with `has(item.data.tags) && …` or an optional,
  `item.data.?tags.orValue([])`. Rule tests catch the difference (see
  [Rule tests](#rule-tests)).
- **`no-cycles`** reports each strongly connected component of more than one
  entity, and each entity related to itself.
- **`same-value`** takes `select` and `field`, and reports the distinct values
  when there is more than one (an absent field counts as `null`).

Any body but `must` takes an optional `message`, a CEL expression over
`violation` (its keys), `item`, `from` and `to`, that replaces the generated
message. A `never` rule's message also reads `path`, the entities from `from` to
`to` in order (the shortest path, for `reach: transitive`), so it can name the
hops in its own words:

```yaml
message: >-
  prose.code(from.label) + ' reaches the database through '
  + path.map(entity, prose.code(entity.label)).join(' → ') + '.'
```

A rule that reports more than 10,000 violations is an error.

### Violations

A violation is keyed by its rule and by IDs or values from the extraction, named
for the role each plays in the rule's body:

| Violation                            | Keys                       | Values                                                      |
| ------------------------------------ | -------------------------- | ----------------------------------------------------------- |
| `never`, `only`, relationship `must` | `from`, `to`               | the source entity and the target entity                     |
| a missing row (`missing: violation`) | `from`                     | the entity with no row                                      |
| `values`                             | `entity`, `field`, `value` | the entity, the rule's field path and the offending value   |
| entity `must`                        | `entity`                   | the entity                                                  |
| `no-cycles`                          | `members`                  | the component's member IDs, sorted                          |
| `same-value`                         | `field`, `value`           | the rule's field path and the distinct values found, sorted |

Several relationships between one pair are one violation, with each as evidence.
Every violation carries a message naming its rule, such as:

> `@acme/example` (`data.path` `packages/example`) has no `layers` row
> (workspaces-depend-downward).

A generated message names each entity by its label, as people know it, and by
its ID only where another entity of the extraction has the same label (or it has
none). A relationship's message says it with its kind's verb, as people say it,
then the rule's description as the explanation:

> `@demo/web` depends on `@demo/billing` directly (web-skips-billing). The web
> app reaches billing only through the API.

The built-in extractors' kinds have verbs (`dependencies` and `depends-on`
"depend on", `devDependencies` "depend on … in development", `imports`, `calls`
and so on); a kind without one is named (`` is related to `b` by `wires` ``). A
transitive `never` violation says the path:
`` `ui` reaches `db` through `ui` → `api` → `db` (ui-never-reaches-db). `` and
the description. Keys and exceptions always use IDs.

## Exceptions

Exceptions are listed under their rule. An entry names one violation by its
body's keys (`from` and `to`; `entity`, `field` and `value`; `entity`; `field`
and `value`; or `members`) and gives a `reason`, which may not be empty:

```yaml
exceptions:
  - entity: crate:projections-engine
    field: data.capabilityModules.jsonValue
    value: src/pairing
    reason: Pairing selects, from a definition read as untyped JSON, the part the digest covers.
```

- `via`, for a relationship rule, is a relationship selector every relationship
  of the violation must match: an exception granted for a build-time bundle
  doesn't cover a run-time load between the same pair.
- A **budget** gives `max` in place of the last key (`to` or `value`), and
  accepts up to that many violations on its `from` or `entity`. For one rule and
  subject, entries are either exact or one budget.
- A rule with `reach: transitive` takes no exceptions.

After evaluation, each violation and entry is classified:

| State      | When                                                           | Effect                                          |
| ---------- | -------------------------------------------------------------- | ----------------------------------------------- |
| excepted   | An entry matches the violation and accepts it.                 | Reported with the entry; doesn't fail the step. |
| unexcepted | No entry matches, or the one that matches doesn't accept it.   | Fails a `required` rule; warns for `advisory`.  |
| stale      | An entry matches no violation.                                 | Fails the step.                                 |
| loose      | A budget's `max` is above the number of violations it matches. | Fails the step.                                 |

A violation an entry matches but doesn't accept (outside its `via`, or one of
more violations than its budget) is reported with the entry and why. When an
entity has more violations than its budget, none of them is excepted.

Stale and loose are conclusions from an absence, so they are drawn only when:

- the extraction used the definition's **canonical inputs** (a local run with
  other inputs, or a supplied extraction, enforces what it observes but never
  finds an exception stale or loose);
- the extraction declares complete everything the rule reads; and
- the exceptions are **current**: recorded against the extractor and identity
  version that made the extraction.

### Identity versions

An exception names its violation by IDs, and an ID means the same item only for
one way of writing IDs. Each built-in extractor has an **identity version**,
recorded as the extraction's `provenance.extractor.version`, that changes
whenever a release changes how it writes IDs (`nestjs-di` is at 4,
`aspire-app-model`, `cargo-dependencies`, `dotnet-di` and `spring-di` at 2, the
others at 1). The rules file records the version its exceptions were recorded
against:

```yaml
recorded-with: {extractor: cargo-dependencies, version: '2'}
```

When an extraction's extractor or version differs, the exceptions aren't
current: observed violations are enforced as usual (an exception still accepts
the violation its keys name), but no exception is found stale or loose, the
document's `exceptions.message` says to re-record them, and its enforcement is
at least `warn`. Everything still comes from one revision: its rules file and
its extraction. A file without `recorded-with` is never checked. The recording
command keeps a file's `recorded-with` current, and adds one when it writes IDs
(adds an entry, or moves one to renamed IDs). Paying debt down, by removing
entries or lowering budgets, writes no ID, so it doesn't add one, and its diff
shows only the debt paid.

### Renames

A definition's `correspondence` declares that an item was renamed, and the
runner records it as the item's `previousIds`. When a stale entry's IDs, renamed
that way, name a violation no entry matches, and the renamed entry wouldn't
cover the same violations as another entry the rule keeps, the rule's result
lists the entry in `movedExceptions`, with its renames. The renaming revision
still fails, since it changed what the entry names, but recording moves the
entry to the new IDs and keeps its reason, so the diff reads as one debt renamed
rather than one paid and one new.

## Outcomes and enforcement

Evaluating a rule has one of four outcomes:

| Outcome        | Meaning                                                                                          |
| -------------- | ------------------------------------------------------------------------------------------------ |
| `pass`         | The model supports the rule, and it is complete enough for it.                                   |
| `violation`    | The model contains a counterexample, reported with the IDs of the offending items.               |
| `inconclusive` | No counterexample was observed, and the rule reads data the extraction doesn't declare complete. |
| `error`        | The rule couldn't be evaluated against this extraction, such as a type mismatch in its data.     |

What an outcome means in CI is the rule's `enforcement`:

- `fail` for a `required` rule with an unexcepted violation, for any rule with a
  stale or loose exception, and for a rule whose outcome is `error`;
- `warn` for an `advisory` rule with an unexcepted violation, and for an
  `inconclusive` rule (`fail` with `--strict`);
- `pass` otherwise. A rule whose only violations are excepted has an `outcome`
  of `violation` and an `enforcement` of `pass`.

The document's `enforcement` is `fail` when any rule's is, `warn` when any
rule's is, and `pass` otherwise.

**Completeness.** A rule's coverage is complete when the extraction declares
complete every kind its selections match and every `data` field its selectors,
body and lookups read; a CEL expression may read any field of its kinds.
Extractions don't declare completeness yet, so an extraction is treated as
complete, and the verification document records `completenessDeclared: false`.
Rule test cases can declare it, to test `inconclusive` outcomes. A failing
`must` on an extraction that doesn't declare complete what it reads is
inconclusive rather than a violation, since its counterexample may rest on a
missing fact; the violations of every other body are always witnessed.

## Rule tests

A rule tests file, `rules.test.yaml` beside `rules.yaml`, holds cases. Each
gives one extraction, inline and stating its schema, and what each rule must
find in it:

```yaml
format: projections.rule-tests
version: 0
cases:
  - name: a workspace without a layer row is reported once
    rules: [workspaces-depend-downward]
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities: []
      relationships: []
    expect:
      workspaces-depend-downward:
        outcome: violation
        selected: 1
        violations:
          - from: workspace:./packages/example
```

- `rules` limits a case to the rules it lists; `expect` gives each of them its
  `outcome`, optionally `selected` (how many items it judged), and for a
  violation every violation by its keys, so a rule that fires too often fails as
  surely as one that never fires.
- `completeness` declares what the case's extraction leaves partial:
  `{entities: {<kind>: partial}}`, or per field,
  `{entities: {<kind>: {fields: {data.<field>: partial}}}}`. Anything it doesn't
  name is complete.
- Cases evaluate rules without their exceptions.
- A case whose items hold an empty list or object directly in `data` is also
  evaluated with those fields left out, as extractors that omit empty
  collections write it, and fails unless each rule finds the same outcome and
  violations both ways. So a case written with `attributes: []` can't pass a
  rule that errors on the real extraction.

Across its cases, every rule must report at least one violation, and have a
**conforming witness**: an item it judges and doesn't report (two or more
entities that agree, for `same-value`); for `never` and `no-cycles`, a passing
case in which every entity selector the body names matches an entity (and, for
`no-cycles`, relationships are selected). An empty selection passes, but
witnesses nothing. `projections check -p <id>` runs a projection's rule tests.

## Commands and exit status

- `projections enforce [REVISION]` extracts each projection that has a rules
  file and enforces its rules; `--json` prints a `projections.enforce` document
  (`cli/enforce/v0.json`) holding a verification document per projection. It
  exits 0 when every projection passes or only warns, and 1 when any fails;
  `--strict` makes an inconclusive rule fail. `--from FILE` judges a saved
  extraction (as `show --output` writes it) or extractor output instead of
  extracting, and exits 2, judging nothing, for a file that is neither or is
  another projection's ([errors](../runner/commands.md#errors)).
- `projections enforce --record` rewrites the working tree's rules files from a
  canonical, fully covered evaluation, keeping comments and order: it removes
  stale entries, moves renamed ones, lowers loose budgets and writes
  `recorded-with` when it writes IDs or the file already has one. A moved budget
  is lowered to the violations it then covers. `--add` appends an exact entry,
  with an empty reason, for each violation no entry matches, moved or not; it
  adds none for a rule with `reach: transitive`, or for a violation an entry
  matches but doesn't accept, which it lists for a person to decide.
- `projections check` runs the rule tests ("Rule tests") and enforces the rules
  on the working tree ("Structural rules"), each a step that passes, warns or
  fails like the projection's enforcement.
- `projections show --all`, which the GitHub Action runs, carries each
  projection's verification document in its batch, and the Action writes it to
  `verifications/<id>.json` in the artifact, records it in the manifest, and
  fails the job when one fails (its `enforce` input).

## The verification document

The projection step writes a verification document with each extraction it
enforces rules on:

```json
{
  "format": "projections.verification",
  "version": 0,
  "projection": "self-topology",
  "revision": "4f1c…",
  "extraction": {"digest": "sha256:…", "inputs": {}, "canonicalInputs": true, "completenessDeclared": false},
  "rules": {"path": ".github/projections/self-topology/rules.yaml", "digest": "sha256:…"},
  "exceptions": {"current": true, "recordedWith": null, "extractor": null},
  "selectors": {"engine": {"collection": "entities", "description": "…", "matched": 5, "unmatchedGlobs": []}},
  "enforcement": "pass",
  "results": [
    {
      "rule": "engine-json-at-the-boundary",
      "description": "…",
      "body": "values",
      "level": "required",
      "outcome": "violation",
      "coverage": "complete",
      "selected": 1,
      "violations": [
        {
          "entity": "crate:projections-engine",
          "field": "data.capabilityModules.jsonValue",
          "value": "src/pairing",
          "message": "`crate:projections-engine` has `src/pairing` in `data.capabilityModules.jsonValue`, outside `src/main`, `src/parse` and `src/wasm` (engine-json-at-the-boundary).",
          "evidence": {"entities": ["crate:projections-engine"], "relationships": []},
          "exception": "/rules/1/exceptions/0",
          "reason": "…"
        }
      ],
      "enforcement": "pass",
      "excepted": 1,
      "unexcepted": 0,
      "staleExceptions": [],
      "looseExceptions": [],
      "movedExceptions": [],
      "pointer": "/rules/1",
      "takesExceptions": true
    }
  ]
}
```

`exception`, `staleExceptions`, `looseExceptions` and `pointer` are JSON
pointers into the rules file at the same revision. `rules.digest` covers the
file's canonical form, so comments and layout don't change it. `missing` lists
what a partially covered rule reads that isn't declared complete, and `error`
says why a rule couldn't be evaluated.

Every reader presents a document the same way: a stale exception that
`movedExceptions` lists is moved by `projections enforce --record`, keeping its
reason, rather than removed, and an unexcepted violation with `rejectedBy` names
the entry that matched it and why it didn't accept it. The CLI prints this, the
host's verification panel shows it and the GitHub Action annotates and
summarizes it. `@githubnext/projections-schemas` exports this reading
(`exceptionFindings`, `exceptionAdvice`, `unexceptedViolations` and
`rejectionAdvice`), and its `fixtures/verifications.json` holds documents the
rules evaluator made, for readers' tests.

## Evaluation

Rules are evaluated by the rules interpreter module (`rules.wasm`), the same
module that runs comparator files, through its `projections_rules_enforce` and
`projections_rules_test` exports. Every host runs it in the comparator runtime's
sandbox, with its fuel and memory bounds, so evaluation needs no trust and gives
the same verdict for the same inputs. Recording runs there too, through
`projections_rules_record`: it rewrites the file from the module's own judgement
of each exception, so enforcing what it writes against the same extraction finds
no exception stale, loose or moved. Extractors never see rules or exceptions, so
a rule cannot change the facts it judges.
