```text
Examples:
  projections enforce                                every projection with rules, on the working tree
  projections enforce -p workspace-dependencies      one projection's rules
  projections enforce origin/main --trust            a commit, as CI enforces it
  projections enforce -p self-topology --json        the projections.enforce document
  projections enforce --sarif rules.sarif            also as SARIF 2.1.0, for code scanning
  projections enforce -p deps --from saved.json      a saved extraction (show -p deps --output saved.json)
  projections enforce -p self-topology --record      pay down recorded exceptions
  projections enforce -p self-topology --record --add   also record new violations, each needing a reason
```

Rule tests (<id>/rules.test.yaml) run with projections check. See
docs/guides/structural-verification.md.
