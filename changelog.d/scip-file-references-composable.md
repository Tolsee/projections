---
section: authoring
---

- **Leave out your generated files and draw your components in `scip-file-references`** (#1209). `scip-file-references` was decomposed and is now composable: it is built from its public library, the `projections-extractor-scip` crate, whose named passes (`index`, `documents`, `definitions`, `references`, `graph`) read or produce the index, find each symbol's definitions, connect the files and draw them. Files your codegen writes are documents a pass after `documents` leaves out, so their references aren't drawn; your components, layers or ownership are what a pass after `graph` draws around and on the files. The extractor keeps every file and reference the built-in draws; see [Extending](packages/extractors/scip-file-references/README.md#extending). The built-in's extractions are unchanged.
