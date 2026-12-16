---
section: authoring
---

- **Apply your own package conventions to `swift-package-dependencies`** (#1202). `swift-package-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-swift-packages` crate, whose named passes (`packages`, `pins`, `graph`, `limitations`) read the package and its local packages, read `Package.resolved`, draw the targets, products and packages, and name the manifests a static read left out. A pass in a small Rust custom extractor can change the manifests before the graph is drawn (leave out your test targets, say), from their typed model (`Manifest`, `Target`, `Product`), or draw what your conventions mean beside it, such as the layer a target belongs to, keeping every other item the built-in draws under the same IDs; see [Extending](packages/extractors/swift-package-dependencies/README.md#extending). The built-in's extractions are unchanged.
