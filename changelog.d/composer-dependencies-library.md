---
section: authoring
---

- **Add your own package conventions to `composer-dependencies`** (#1208). `composer-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-composer` crate, whose named passes (`projects`, `lockfiles`, `graph`) read every `composer.json` and `composer.lock`, resolve each requirement and draw the packages. A convention Composer knows nothing about, such as the layer or owning team each package records under `extra`, becomes a pass in a small Rust custom extractor, which can read each project's whole manifest and the locked package behind each package; see [Extending](packages/extractors/composer-dependencies/README.md#extending). The built-in's extractions are unchanged.
