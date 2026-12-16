---
section: authoring
---

- **Apply your own dependency conventions to `nuget-dependencies`** (#1194). `nuget-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-nuget` crate, whose named passes (`assets`, `graph`, `limitations`) import or restore each project's `project.assets.json`, draw the projects, target frameworks and resolved packages, and say how they were read. A pass in a small Rust custom extractor can leave projects out before the graph is drawn (your test projects, say), from their typed assets (`Project::name`, `Project::targets`), or draw what your conventions mean beside it, such as which team owns a package, keeping every other item the built-in draws under the same IDs; see [Extending](packages/extractors/nuget-dependencies/README.md#extending). The built-in's extractions are unchanged.
