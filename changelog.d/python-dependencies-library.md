---
section: authoring
---

- **Add your own package conventions to `python-dependencies`** (#1212). `python-dependencies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-python-packages` crate, whose named passes (`projects`, `lockfile`, `graph`) read each `pyproject.toml` and the `uv.lock`, `poetry.lock`, `pdm.lock` or requirements files and draw the packages. A convention your package manager knows nothing about, such as the private index your own packages come from or the team each workspace member records in a `[tool.<team>]` table, becomes a pass in a small Rust custom extractor, which can read each project's whole `pyproject.toml` and the locked package behind each package; see [Extending](packages/extractors/python-dependencies/README.md#extending). The built-in's extractions are unchanged.
