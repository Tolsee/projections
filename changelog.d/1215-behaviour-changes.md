---
section: behaviour-changes
---

- **A file read instead of extracting that a command can't use exits 2, an input error** (#1215). When the file `show`, `check` or `enforce --from`, or `compare --before-extraction` or `--after-extraction`, names is neither a saved document nor extractor output (or is another `-p` projection's, or for `enforce` a saved extraction edited after it was saved), the command judges nothing and exits 2, as for an invalid command line, rather than 1. With `--json` it prints a `projections.error` document (`INVALID_INPUT`, or `INVALID_EXTRACTION` for extractor output the Engine rejects) whose message names the formats it takes, never a `projections.enforce` document that fails. A failed rule or check still exits 1. Scripts that test for a nonzero status are unaffected; ones that expected exactly 1 for a bad input file should accept 2. `show -p ID --from` and `compare -p ID` with another projection's saved document, which used to ignore `-p`, now fail.
