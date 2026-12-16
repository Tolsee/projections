# Structural rules for editors

The [stdio backend](stdio-backend.md) lists, runs and enforces a projection's
[structural rules](../contracts/structural-rules.md) and their tests for
editors, through `request`, as it does
[comparator tests](stdio-backend.md#comparator-tests). None of these routes
answers in offline review or fixtures mode.

- `GET /api/rule-tests` parses each defined projection's rule tests
  (`rules.test.yaml` beside `rules.yaml`, or the flat layout's
  `<id>.rules.test.yaml`) without running them:
  `{"files": [{"path", "rules", "projections": [id], "cases": [{"id", "name", "index", "location"}], "diagnostics": [...]}], "rules": [{"projection", "path"}]}`.
  `rules` lists every projection's rules file, tested or not, so a test view
  lists a Rules check before it has run. A case's `id` is its name (made unique
  with ` (2)` and so on) and its `location` its name's. A tests file that
  doesn't parse, or rules that can't be read (tests without a rules file, say),
  has no cases and says why in `diagnostics`.
- `POST /api/rule-tests/run` takes `{"path"?, "cases"?, "projection"?}` and runs
  every rule tests file, one `path`, chosen cases of it (only those run, in the
  interpreter too, so one case's outcome never depends on another's cost, and
  `coverage`, which takes every case, is then empty), or one projection's:
  `{"results": [{"path", "rules", "projection", "cases": [...], "diagnostics": [...], "coverage": [...], "durationMs"?}]}`.
  A case is
  `{"id", "name", "status": "pass"|"fail", "location", "failures": [{"rule"?, "message", "location", "expected"?, "actual"?}]}`:
  the failures of one rule the case expects something of are one failure, at its
  expectation's `outcome`, with the expectation and what the rule found (shaped
  like it: its `outcome`, `selected` when the case gives it, and its violations'
  keys) as indented JSON text when they differ; other failures (an invalid
  extraction, a rule that finds something else once empty fields are left out)
  are at the case. `coverage` lists each rule that never reports a violation or
  has no conforming witness, `{"rule", "problems": [text], "location"}`, at the
  rule's `id` in the rules file. A rules or tests file that doesn't load has no
  cases, and its `diagnostics` are at their places in that file. Rule tests run
  in the sandboxed rules interpreter and read only the two files, so they need
  no `--trust`. They have no snapshots: `update` is refused (400).
- `POST /api/enforce` takes `{"projection"?, "strict"?}` and starts a job
  (`202`, as `POST /api/jobs` does: poll `GET /api/jobs/:id`, cancel with
  `POST /api/jobs/:id/cancel`), since extracting can take far longer than a
  request may. The job extracts the working tree for each projection with a
  rules file (or the one given) and enforces its rules, as `projections enforce`
  does; once `completed`, its `enforcement` is
  `{"enforcement": "pass"|"warn"|"fail", "projections": [{"projection", "rules", "enforcement", "problems": [...], "verification" | "error"}]}`.
  A projection whose rules couldn't be enforced (rules that don't load, or an
  extraction that failed) has `error` (a diagnostic) in place of its
  `verification`. Each problem is
  `{"rule", "level": "error"|"warning"|"note", "message", "location": {"path", "line"?, "column"?}}`,
  the [SARIF](../guides/structural-verification.md) log's result for it: an
  unexcepted violation at the code its evidence cites, else at its rule in the
  rules file, `error` for a required rule and `warning` for an advisory one; a
  rule that errs (`error`) or is inconclusive (`note`) at the rule; a stale or
  loose exception (`error`) at the exception; and rules that don't load
  (`unenforceable-rules`) at each diagnostic's place. Excepted violations are
  accepted, so they aren't problems. Extracting runs a repository extractor only
  with `--trust`; without it, that projection's `error` says so.

`projections check`'s Structural rules step (`rules`) carries the same
`problems` beside its `verification`, and its Rule tests step (`rule-tests`)
carries those of a tests file that doesn't load, so the `check` tool's steps
give an editor's Problems what a run found.
