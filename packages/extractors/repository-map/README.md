---
description: "The revision's files as a sized directory tree (graph/v0)"
---

# Repository map — `graph/v0`

Maps the captured revision's tracked and untracked nonignored files as a
directory/file hierarchy, presented by the `file-packing` renderer: every file a
circle sized by its bytes, inside its folders' circles. `inputs.include` and
`inputs.exclude` are glob arrays (`*`, `**` and `?`); by default every file is
mapped. File entities record their `path` and `size` in bytes: the size of the
revision's blob (a symlink's is its target path), so the same revision always
maps the same way. With `inputs.lines: true` each text file also records `lines`
(binary files, with a NUL byte in their first 8,000 bytes as Git decides, record
none). Symlinks are represented without being followed, and directories carry no
size; renderers aggregate it. The state is limited to the definition's entity
limit, `execution.maxEntities` (50,000 by default); narrow larger repositories
with globs rather than relying on truncation.

Reading the file list executes nothing and does not require `--trust`.
`projections explore` does not propose it; adopt it with
`projections adopt repository-map`.

## Extending

A convention of your own, such as leaving out the code your generators write or
showing the team that owns each file, is a pass over the files the built-in
selects. The extension is a custom extractor: a small Rust program that runs the
[`repository-layout`](../repository-layout/README.md) library's `main` with the
default composition and your pass. It draws every directory and file the
built-in draws, under the same IDs, with what your pass changes:

```rust
use projections_extractor_repository_layout::{PASS_FILES, Pass, defaults};

fn main() -> std::process::ExitCode {
    // The team's generators write under `generated/` directories, which aren't worth a place on the map.
    let without_generated = Pass::new("without-generated", |layout| {
        layout.files.retain(|file| !file.path.split('/').any(|segment| segment == "generated"));
        Ok(())
    });
    projections_extractor_repository_layout::main(defaults().after(PASS_FILES, [without_generated]))
}
```

```json
{
  "id": "repository-map",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/repository-map/Cargo.toml"],
    "sources": ["tools/repository-map"]
  },
  "renderer": "file-packing"
}
```

The [`repository-layout` README](../repository-layout/README.md) describes the
options and line counter, the passes and the complete example its extension
conformance test runs.

## Tests

`tests/output.rs` pins the extraction (or failure) in `tests/fixtures/goldens`,
byte for byte: the CLI's own cases, every input in each valid and invalid form,
line counts (empty, unterminated, CRLF and binary files, and a NUL either side
of the 8,000 bytes sniffed), `.git` directories and deep nesting, symlinks, the
entity limit, listed files that are missing or leave the repository, which of
several errors a revision fails with (a path that leaves the repository, a file
that can't be read, the entity limit, file by file, and the file list before any
input), and an empty revision. After an intentional change, regenerate them with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-repository-map`
and review the diff.
