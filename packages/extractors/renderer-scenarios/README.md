---
description: "Renderer fixture scenarios as data, for the gallery renderer (graph/v0 with scenarios/v0)"
---

# Renderer scenarios — `graph/v0` with `scenarios/v0`

`renderer-scenarios` reads every
[`projections.scenarios`](../../../docs/contracts/scenarios.md) document in the
revision (`**/scenarios.json` by default) and describes each scenario as data:
the renderer that draws it, and its synthetic extraction, or its before and
after and their comparison. The [`gallery`](../../renderers/gallery/README.md)
renderer presents them, each drawn by its own renderer, nested.

```json
{
  "id": "renderer-gallery",
  "extractor": "renderer-scenarios",
  "renderer": "gallery",
  "inputs": {"include": ["packages/renderers/*/scenarios.json"]}
}
```

- `include` (optional): globs of the documents to read; `**/scenarios.json`
  without it. A matching file of another format is left out, with a diagnostic.
- `exclude` (optional): globs of documents to leave out.

Each document is a `scenarios` entity (`data.path`, and `data.renderer` when it
names a default) that `contains` its `scenario` entities. A scenario's `data`
has `renderer` (a built-in name, or a custom bundle's manifest name with
`bundle`, its directory), its resolved `group`, `description`, `presentation`
and `mode`: `extraction` with `extraction`, or `comparison` with `before`,
`after`, `comparison` and `comparator` (`default` or the comparator file's
path). Extractions are normalized by the Engine; files may hold a raw extraction
or a saved `projections.extraction` document. The
[scenarios model](../../../docs/models/scenarios-model.md) defines the
`scenarios/v0` vocabulary.

Comparisons are computed with the runner's comparison service
(`Context::compare`): the default comparator module, or the scenario's
comparator file read from the examined revision, both run in the comparator
runtime's sandbox and validated by the Engine, exactly as for a projection.
Comparator files are data, so nothing here runs repository code and it never
needs trust. The `projections` CLI provides the service to its built-in
extractors; elsewhere the extraction fails, saying so.

Scenario IDs are `scenario:<document path>:<scenario id>`, so moving a document
replaces its scenarios. The extraction fails, naming the document and scenario,
on an unknown field, a duplicate or unsafe scenario ID, a path that is absolute,
a URL or leaves the project, an invalid extraction, or a comparator that fails.
Custom renderer bundles are named, never run.

## Extending

A convention of your own, such as leaving out your team's draft scenarios or
showing on each scenario the team that owns its renderer, is a pass over the
documents and scenarios the built-in reads. The extension is a custom extractor:
a small Rust program that runs the
[`scenario-catalog`](../scenario-catalog/README.md) library's `main` with the
default composition and your pass. It draws every document and scenario the
built-in draws, under the same IDs, with what your pass changes:

```rust
use projections_extractor_scenario_catalog::{PASS_DOCUMENTS, Pass, defaults};

fn main() -> std::process::ExitCode {
    // The team's draft scenarios have IDs starting `draft-`; they aren't shown until they're done.
    let without_drafts = Pass::new("without-drafts", |catalog| {
        for document in &mut catalog.documents {
            document.scenarios.retain(|scenario| !scenario.id.starts_with("draft-"));
        }
        Ok(())
    });
    projections_extractor_scenario_catalog::main(defaults().after(PASS_DOCUMENTS, [without_drafts]))
}
```

```json
{
  "id": "renderer-gallery",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/renderer-scenarios/Cargo.toml"],
    "sources": ["tools/renderer-scenarios"]
  },
  "renderer": "gallery"
}
```

Comparing a scenario's before and after needs the comparison service, which the
`projections` CLI gives only its built-in extractors. Run as a command, an
extension draws scenarios that show one extraction; one with a before and after
fails the extraction, saying so.

The [`scenario-catalog` README](../scenario-catalog/README.md) describes the
reader, the document and scenario model, the passes and the complete example its
extension conformance test runs.

## Tests

`tests/scenarios.rs` checks what each scenario's entity holds: its renderer and
bundle, group, normalized extractions, comparison and review, the documents
`include` and `exclude` choose, and the failures that name their document and
scenario. `tests/output.rs` pins the extraction (or failure) and diagnostics for
every input form, document, scenario, renderer, extraction and comparator edge,
the size limits, a nested project and an empty revision in
`tests/fixtures/goldens`, byte for byte, with a stand-in for the comparison
service.
