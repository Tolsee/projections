---
description: "The core of repository-map, public so a team composes its own conventions on top"
---

# Repository layout

`projections-extractor-repository-layout` is the core of the
[`repository-map`](../repository-map/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_repository_layout::extract(cx, projections_extractor_repository_layout::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_repository_layout::main(defaults().after(PASS_FILES, [without_generated()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-repository-layout = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `Options::read(definition)` reads the definition's inputs (`include`,
  `exclude` and `lines`, in that order; the first that isn't valid is the error)
  and its entity limit (`execution.maxEntities`, else `DEFAULT_MAX_ENTITIES`,
  50,000). `selects(path)` says whether a path is mapped: it isn't in a `.git`
  directory (`in_git_directory`), matches an include when there are any, and
  matches no exclude.
- `line_count(bytes)` counts a text file's lines, newline-terminated ones plus a
  final unterminated one, or gives `None` for binary content: a NUL in its first
  `SNIFFED_BYTES` (8,000), as Git decides. Files are read up to
  `MAX_LINE_BYTES`.
- `directory_id(path)` and `file_id(path)` are the IDs the built-in gives a
  directory (`directory:<path>`, `directory:.` for the root) and a file or
  symlink (`file:<path>`); each relationship from a directory to what's in it is
  `contains:<child's ID>`.

## Passes

A `Pass` is a named step over the `Layout` passes share: the extractor's context
(`cx`), the `options`, the `files` selected (each a `File`: its `path`, its
`size` in bytes, whether it's a `symlink`, its `lines` and more `data` for its
entity), the `entities`, `relationships` and `metadata` drawn, and the error the
files `stopped` at, if any. `defaults()` is, in order:

| Pass      | What it does                                                                                                                                              |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `options` | Lists the revision's files, then reads the definition's inputs and entity limit.                                                                          |
| `files`   | Selects the files to map, in the revision's order, each with its size; they stop at a path that leaves the repository.                                    |
| `lines`   | When `inputs.lines` asks, counts each file's lines, but a symlink's, up to the file that passes the entity limit; they stop at a file that can't be read. |
| `tree`    | Draws the root, each directory some file is in and each file, inside its parent; fails past the entity limit, else where the files stopped.               |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Leave files out after `files`: the directories only they were in aren't drawn,
and no relationship points at them. Add to what a file's entity shows before
`tree` (`File::data`). The files stop at an error rather than fail there, so the
extraction fails with the error the earliest file meets, the entity limit
included, as when each file is read and drawn in turn. A pass after `files` can
call `Layout::check_file_limit` to fail before any file is read when the files
alone are more than the limit allows; the built-in doesn't. Items an extension
adds use an ID prefix of its own, never the built-in's (`directory:`, `file:`
and `contains:`).

## Extending

A team's conventions are passes of its own. This one leaves out the code the
team's generators write under `generated/` directories, after `files`, and
before `tree` gives each file the team that owns it, read from the `OWNERS` file
at the repository's root (a path prefix and a team on each line; the longest
prefix wins):

```rust
use projections_extractor_repository_layout::{PASS_FILES, PASS_TREE, Pass, defaults};
use serde_json::json;

fn without_generated() -> Pass {
    Pass::new("without-generated", |layout| {
        layout
            .files
            .retain(|file| !file.path.split('/').any(|segment| segment == "generated"));
        Ok(())
    })
}

fn owners() -> Pass {
    Pass::new("owners", |layout| {
        let owners = layout.cx.read_source("OWNERS")?;
        let rules: Vec<(&str, &str)> = owners
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once(' '))
            .collect();
        for file in &mut layout.files {
            let owner = rules
                .iter()
                .filter(|(prefix, _)| file.path.starts_with(prefix))
                .max_by_key(|(prefix, _)| prefix.len());
            if let Some((_, team)) = owner {
                file.data.insert("owner".into(), json!(team));
            }
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_repository_layout::main(
        defaults()
            .after(PASS_FILES, [without_generated()])
            .before(PASS_TREE, [owners()]),
    )
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that each file
shows the team that owns it, that the generated code is off the map with the
directories only it was in and no relationship pointing at them, and that every
other directory and file the built-in draws is there, unchanged but for its
owner, with the same relationships.

## Tests

```sh
cargo test -p projections-extractor-repository-layout
```

The built-in's output, pinned on its inputs and edge cases, is
[`repository-map`](../repository-map/README.md#tests)' tests.
