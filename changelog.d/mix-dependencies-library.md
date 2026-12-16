---
section: authoring
---

- **Add your own package conventions to `mix-dependencies`** (#1210). `mix-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-mix` crate, whose named passes (`projects`, `lockfile`, `graph`) read each `mix.exs` and `mix.lock` and draw the packages. A convention Mix knows nothing about, such as the Hex organization your own packages come from or the team each umbrella application records in its `mix.exs`, becomes a pass in a small Rust custom extractor, which can read each project's `project/0` keyword list and the locked package behind each package; see [Extending](packages/extractors/mix-dependencies/README.md#extending). The built-in's extractions are unchanged.
