---
section: authoring
---

- **Add your own gem conventions to `bundler-dependencies`** (#1206). `bundler-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-bundler` crate, whose named passes (`files`, `read`, `graph`) choose and read the `Gemfile.lock` or gemspec and draw the gems. A convention Bundler knows nothing about, such as the private gem server your own gems come from or which team owns each one, becomes a pass in a small Rust custom extractor, which can read the locked spec and source behind each gem; see [Extending](packages/extractors/bundler-dependencies/README.md#extending). The built-in's extractions are unchanged.
