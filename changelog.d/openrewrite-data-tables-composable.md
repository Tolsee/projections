---
section: authoring
---

- **Draw your own recipes' data tables beside OpenRewrite's** (#1205). `openrewrite-data-tables` was decomposed and is now composable: it is built from its public library, the `projections-extractor-openrewrite` crate, whose named passes (`tables`, `uses`, `dependencies`) find and read the tables and draw each source file's uses and each build project's dependencies. A data table your own recipe exports, which the built-in ignores, is one a pass after `uses` reads with the library's CSV reader to draw what it says about each source file; a rule of your own, such as which modules may use an internal package, is a pass that annotates the uses. The extractor keeps every module, source, package and artifact the built-in draws; see [Extending](packages/extractors/openrewrite-data-tables/README.md#extending). The built-in's extractions are unchanged.
