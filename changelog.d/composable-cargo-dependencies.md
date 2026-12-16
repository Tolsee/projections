---
section: authoring
---

- **Apply your own dependency conventions to `cargo-dependencies`** (#1207). `cargo-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-cargo-packages` crate, whose named passes (`metadata`, `packages`, `graph`) import or resolve `cargo metadata`, read its packages with their stable IDs and dependencies, and draw them. A pass in a small Rust custom extractor can leave packages out before the graph is drawn (your `xtask` crate, say), from their typed model (`Package`, `Dependency`), or draw what your conventions mean beside it, such as the crates your own registry publishes, keeping every other item the built-in draws under the same IDs; see [Extending](packages/extractors/cargo-dependencies/README.md#extending). The built-in's extractions are unchanged.
