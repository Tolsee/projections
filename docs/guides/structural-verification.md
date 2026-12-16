# Structural verification

Tests run code and observe what it does. **Structural verification** inspects a
model of what the system is made of and how its parts connect, and judges that
model against rules: "the UI never depends on the database", "renderers do no
file or network I/O", "every workspace has a place in the layer table". A
projection's extraction is that model, so you can write rules about it.

Each rule is true or false of one revision, whether or not a pull request
touched the files involved. Rules never judge a comparison or a change: a rule
about a change passes or fails depending on which two revisions are compared,
while a rule about the extraction holds or doesn't for the commit in hand.

This guide writes a first rule, tests it, runs it locally and enforces it in CI.
[Structural rules](../contracts/structural-rules.md) specifies every part of the
format.

## Write a rule

Rules live in the folder of the projection they judge, in
`.github/projections/<id>/rules.yaml`. For the built-in `workspace-dependencies`
projection of an npm workspace:

```yaml
# yaml-language-server: $schema=https://schemas.projections.githubnext.com/rules/v0.json
format: projections.rules
version: 0

selectors:
  entities:
    ui:
      description: The UI packages.
      kind: package
      path: 'packages/ui/**'
    data:
      description: The database layer.
      kind: package
      name: '@acme/db'
  relationships:
    production:
      description: Dependencies a package needs at run time.
      kind: [dependencies, peerDependencies, optionalDependencies]

rules:
  - id: ui-never-reaches-db
    description: The UI never depends on the database layer, directly or not.
    enforcement: required
    never:
      select: {from: ui, to: data, via: production}
      reach: transitive
```

- **Selectors** name the sets a rule constrains, once, with a description, so a
  reviewer checks each set in one place. They match `name` and `path` (by glob:
  `*` within a path segment, `**` across them), `kind`, `id` and `data` fields,
  and compose with `in` and `not`; `where` takes a CEL predicate for anything
  else.
- **Bodies** say what must hold: `never`, `only`, `values`, `must`, `no-cycles`
  and `same-value`. The first five read without CEL, so a reviewer sees in a
  diff which constraint moved. `must` takes a CEL `expression` for the rest.
- **Tables** keep shared data, such as a layer table, in rows a reviewer can
  scan; `only` reads them through lookups that say what a missing row means.
- `enforcement: required` fails the step on a violation; `advisory` reports it
  as a warning, for rules being tried out.

## Test it

Rule tests live beside them, in `.github/projections/<id>/rules.test.yaml`. Each
case is one small extraction and what each rule must find in it:

```yaml
format: projections.rule-tests
version: 0
cases:
  - name: the UI reaching the database through the API
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities:
        - {id: ui, kind: package, label: ui, data: {name: '@acme/ui', path: packages/ui/app}}
        - {id: api, kind: package, label: api, data: {name: '@acme/api', path: packages/api}}
        - {id: db, kind: package, label: db, data: {name: '@acme/db', path: packages/db}}
      relationships:
        - {id: ui-api, kind: dependencies, from: ui, to: api}
        - {id: api-db, kind: dependencies, from: api, to: db}
    expect:
      ui-never-reaches-db:
        outcome: violation
        violations:
          - {from: ui, to: db}
  - name: the API alone uses the database
    rules: [ui-never-reaches-db]
    extraction:
      protocolVersion: 0
      schema: graph/v0
      entities:
        - {id: ui, kind: package, label: ui, data: {name: '@acme/ui', path: packages/ui/app}}
        - {id: api, kind: package, label: api, data: {name: '@acme/api', path: packages/api}}
        - {id: db, kind: package, label: db, data: {name: '@acme/db', path: packages/db}}
      relationships:
        - {id: api-db, kind: dependencies, from: api, to: db}
    expect:
      ui-never-reaches-db: {outcome: pass}
```

Every violation is listed by its keys, so a rule that fires too often fails as
surely as one that never fires. Across its cases, every rule must report a
violation and have a **conforming witness**: an item it judges and doesn't
report, or, for `never` and `no-cycles`, a passing case whose selectors match
entities. A rule that passes only because it selects nothing is caught. A case
that writes an empty list or object in `data` (`tags: []`) must also find the
same with that field left out, as many extractors write it, so a `must` that
reads `item.data.tags` without `has()` is caught too.

`projections check -p <id> --no-render` runs the tests (the "Rule tests" step)
and enforces the rules on the working tree (the "Structural rules" step).

## Run it

```sh
projections enforce                      # every projection with rules, on the working tree
projections enforce -p workspace-dependencies
projections enforce origin/main          # a commit, as CI enforces it
projections enforce --json               # the projections.enforce document
projections enforce --sarif rules.sarif  # also as SARIF, for code scanning
```

Every violation names its rule, the offending items and the reason in words, and
where it is in the code: the first file of the revision that its items' evidence
cites (its relationships, then its entities), with the line when the extraction
records one. A violation whose items cite no file, such as a Django model label,
is at its rule in the rules file.

```text
✗ workspace-dependencies (.github/projections/workspace-dependencies/rules.yaml): fail
  ✗ ui-never-reaches-db [required] violation: 1 unexcepted, 0 excepted of 2 selected
      ✗ `ui` reaches `db` through `ui` → `api` → `db` (ui-never-reaches-db). The UI never depends on the database layer, directly or not.
        at packages/ui/package.json
```

The verification document records it as each violation's `location`
(`{path, line}`, the path repository-relative with `/` and its symlinks
followed).

Each rule's words agree with its mark: a rule that nothing violates but whose
exception is stale reads `✗ … 1 stale exception`, with what to do on the next
line, and one whose violations exceptions all accept reads `✓ … excepted`. On a
terminal the marks and results are coloured. `NO_COLOR` turns colour off, and
`FORCE_COLOR` or `CLICOLOR_FORCE` turn it on for a pipe or a recording.

The exit status is 0 when every projection passes or only warns, and 1 when any
fails. `--strict` fails on an inconclusive rule too.

`--from FILE` judges a saved extraction instead of extracting: what
`projections show -p ID --output FILE` wrote, unedited, whose digest and
projection `enforce` checks and which it judges as the revision it records, by
that revision's rules (fetch a commit the clone lacks), or extractor output,
which the working tree's definition of the projection makes a document. A file
it can't judge (anything else, a saved extraction changed after it was saved, or
another projection's) is an input error, not a failed rule: it exits 2 with a
`projections.error` document (`INVALID_INPUT`) that names what `--from` takes,
and judges nothing.

## See it in the viewer

When the Inspector or `projections view` shows one revision of a projection that
has a rules file at that revision, it enforces the rules on the extraction it
shows (the working tree's rules for the working tree). Each item a violation
names gets a marker, muted when an exception accepts every violation on it; the
summary bar counts the violations ("2 rule violations"), a toggle that shows
only the items that break a rule, and beside it opens the whole verification:
every violation with its rule and message, each with the items it names to show
(a relationship by what it joins), the violations that belong to no single item,
such as a cycle, and rules that couldn't judge the extraction, with what they
lacked. Selecting an item, or its marker, opens its details (in
`projections view`, a card beside it; in the Inspector, its Details panel),
which list the rules it breaks with their messages, and an excepted violation's
reason. Stale or loose exceptions, and exceptions recorded against another
extractor, fail or warn the rules though nothing violates them: the summary bar
says so ("1 exception to update") and the panel says what to change. Editing the
rules file enforces it again on the extractions shown. A rules file that can't
be enforced never keeps the extraction from showing: a notice says why (in
`projections view`, that it couldn't be; `projections enforce` says why).

In VS Code, the extension's projection tabs and Inspector panel show the same in
VS Code's controls, and the Testing view runs the rule tests, one item per case
with a gutter button, and each projection's **Rules** check. A Rules check, or
**Projections: Enforce Structural Rules**, puts what the rules find in Problems:
a required rule's violation as an error and an advisory rule's as a warning, at
the code its evidence cites or else at the rule (see
[Structural rules](../../packages/integrations/vscode/README.md#structural-rules)).

## Record existing debt

A rule adopted on an existing codebase usually starts with violations. Rather
than leaving it advisory until everyone learns to ignore it, make it required
and record each existing violation as an **exception** under the rule, with a
reason:

```yaml
    exceptions:
      - from: workspace:./packages/ui/admin
        to: workspace:./packages/db
        reason: The admin console reads reports directly until the reports API ships.
```

Debt can then shrink but never grow: a new violation isn't excepted, and an
exception that matches no violation is **stale** and fails the step, so it is
removed once the debt is paid. A **budget** (`max` in place of `to` or `value`)
accepts up to a count of violations on one entity, for debt that is counted
rather than named; one above its count is **loose** and fails too.

Don't edit exceptions by hand to keep up: `projections enforce --record`
rewrites the rules file from the working tree's extraction, keeping its comments
and order. It removes stale entries, lowers loose budgets, and records the
extractor's identity version (`recorded-with`) when it writes IDs or the file
already records one, so paying debt down changes only the entries paid.
`--record --add` also appends an exact entry for each new violation, with an
empty reason the file rejects until someone writes one.

Two things can change an ID without changing the violation, and neither loses a
reason:

- **A rename in the repository.** Declare it in the definition's
  `correspondence`, as comparisons already use. The renaming revision reports
  the entry as moved, and `--record` rewrites its IDs and keeps its reason.
- **A release that changes how a built-in writes IDs.** Its identity version
  changes with it, and exceptions recorded against another version are never
  found stale or loose: observed violations are enforced, and the step warns
  that the exceptions need re-recording.

## Enforce it in CI

The [Projections Action](../setup/ci.md) is the projection step. For every
projection with a rules file, it enforces the rules read from the commit it
projects, writes a verification document with the extraction in the artifact
(`verifications/<id>.json`), reports each violation as an annotation on the code
its evidence cites, as the CLI located it (the file, and the line when the
extraction records one, so it shows in the pull request's diff) or, when it
cites none, on the rules file, and lists the results in the job summary and pull
request comment: unexcepted violations first, then stale and loose exceptions,
then excepted violations. A failed verification fails the job, separately from
an extraction failure; set the Action's `enforce: false` to report without
failing.

On a pull request, the Action projects GitHub's merge commit, so a rule catches
a violation that only the combination of two pull requests creates, as long as
the second one's checks run after the first merges (a required up-to-date
branch, or a merge queue).

## SARIF and code scanning

`projections enforce --sarif FILE` also writes the result as
[SARIF 2.1.0](https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html),
which GitHub code scanning, the VS Code SARIF viewer and other platforms read
(`projections show --all --sarif FILE` writes the same for the projection step).
It is written from what's on disk, like the rest of enforcement:

- **Rules.** One per rules-file rule, with the ID `<projection>/<rule>`: a
  required rule's level is `error`, an advisory rule's `warning`. They aren't
  security findings, so they have no `security-severity`. Three rules without a
  `/` cover the rules files themselves: `stale-exception`, `loose-exception` and
  `unenforceable-rules`.
- **Results.** One per unexcepted violation, at its location, else at its rule's
  line in the rules file. Excepted violations are accepted, so they aren't
  results. A stale or loose exception is an `error` at the exception, a rule
  that errs an `error` and an inconclusive rule a `note` (an `error` with
  `--strict`) at the rule, and a projection whose rules couldn't be enforced (or
  that couldn't be extracted) an `error` at its rules file.
- **Fingerprints.** Each result's `primaryLocationLineHash` hashes its rule and
  what identifies the violation (its `from`, `to`, `entity`, `field`, `value`
  and `members`, the keys an exception matches on), not its line or the line's
  text, so an alert stays the same alert while lines are added above it or the
  cited line is edited. Code scanning also tracks an alert by its file: when a
  violation's evidence moves to another file, its alert closes and a new one
  opens. `upload-sarif` warns, for each result, that the line hash it computes
  differs from this fingerprint; it keeps the fingerprint.

```json
{
  "ruleId": "workspace-dependencies/ui-never-reaches-db",
  "level": "error",
  "message": {"text": "`ui` reaches `db` through `ui` → `api` → `db` (ui-never-reaches-db). The UI never depends on the database layer, directly or not."},
  "locations": [{"physicalLocation": {"artifactLocation": {"uri": "packages/ui/package.json", "uriBaseId": "%SRCROOT%"}}}],
  "partialFingerprints": {"primaryLocationLineHash": "db88a92e0aa1c32eef27d436071d38ab"}
}
```

The Action uploads it with `sarif: true`, in place of its own violation
annotations, so each violation shows once:

```yaml
permissions:
  contents: read
  security-events: write # upload to code scanning
  actions: read # in a private repository
steps:
  - uses: actions/checkout@v6
    with:
      persist-credentials: false
  - uses: githubnext/projections@v0
    with:
      sarif: true
```

It skips the upload from a pull request from a fork, whose token can't upload;
that run annotates as usual. Like the rest of the Action, it runs on `push` and
`pull_request` only ([events](../setup/ci.md)), so guard the step from a merge
group (`if: github.event_name != 'merge_group'`). Elsewhere, upload the file
yourself with `github/codeql-action/upload-sarif` and a `category` such as
`projections`.

Uploaded to code scanning, violations become alerts under Security → Code
scanning, as problems rather than vulnerabilities, and a pull request's check
annotates the new ones on the lines it changes. Keep in mind:

- **Private repositories need GitHub Code Security.** Public repositories have
  code scanning free.
- **Record an exception; don't dismiss the alert.** The rules file is the source
  of truth: dismissing an alert changes nothing `projections enforce` judges,
  and the next run reports the violation again.
- **`projections enforce` is the gate.** Rely on the enforcement step failing,
  not on code scanning's own pull request check threshold, which judges
  severities rather than your rules' levels and exceptions.
- **A run reports everything.** An alert closes when a later run on its branch
  no longer reports it: once it's fixed or excepted, but also while its
  projection fails to extract, which reports `unenforceable-rules` instead.
- **Limits.** Code scanning accepts at most 25,000 results in a run (and shows
  the first 5,000) and 10 MB of gzipped SARIF. The log holds at most 25,000
  results and says how many it left out; `projections enforce` lists them all.

## What a verdict means

A rule judges a model, and a verdict is only as strong as the model: a positive
rule ("A depends on B") is as reliable as the extractor's precision, while a
negative rule ("no path from A to B") also needs the extraction to be complete
for what it reads. Extractions don't declare completeness yet, so every
extraction counts as complete, and the verification document records
`completenessDeclared: false`. Rule test cases can declare parts of their
extraction partial, which makes a rule with no observed counterexample
`inconclusive` rather than passing.

Extraction can still run code (a DI container, a build), so a verdict holds for
the inputs the definition declares. Exceptions are judged against those
canonical inputs: an extraction made any other way, such as extractor output
supplied with `--from`, enforces what it observes but never finds an exception
stale.
