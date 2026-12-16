---
description: "The core of code-statistics, public so a team composes its own conventions on top"
---

# Code counts

`projections-extractor-code-counts` is the core of the
[`code-statistics`](../code-statistics/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_code_counts::extract(cx, projections_extractor_code_counts::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_code_counts::main(defaults().after(PASS_FILES, [without_third_party()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-code-counts = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
```

## The core

- `Options::read(inputs)` reads the definition's inputs (`languages`,
  `defaultExcludes`, `exclude`, `include` and `tests`, in that order; the first
  that isn't valid is the error). `selects(path)` says whether a path is
  counted, `language(path)` gives its language (its extension's in
  `inputs.languages`, else tokei's) and `is_test(path)` whether it's a test.
  `DEFAULT_EXCLUDES` and `DEFAULT_TESTS` are the defaults.
- `detect(path)` is the language tokei assigns a path by filename or extension,
  never by opening it, and `language(name, label)` the tokei language a name
  names (`LanguageType` is tokei's, re-exported).
- `read(cx, path)` reads a file to count it, or says why it is skipped (a
  `Skip`: `Unreadable` for a symlink or a file that can't be read, `Oversize`
  past `MAX_FILE_BYTES`, `Binary` for a NUL in its first `SNIFFED_BYTES`);
  `is_binary(content)` is that last test.
- `count(language, content)` counts a file's physical `Lines` (code, comment and
  blank) as tokei does, with documentation strings as comments.
- `Totals` sums files and lines; a `Tally` is one language's: all its files',
  its tests', its bytes, the paths counted and more `data` for its entity.
- `by_utf16` orders paths as the Engine orders strings.

## Passes

A `Pass` is a named step over the `Statistics` passes share: the extractor's
context (`cx`), the `options`, the `files` selected (each a `File`: its path,
language and whether it's a `test`), the files `counted` (each a `Counted`: its
path, the `language` group it counts toward, whether it's a test, its `lines`
and `bytes`), each language's `Tally` in `languages`, the files `skipped`, the
`entities` and more `metadata`. `defaults()` is, in order:

| Pass        | What it does                                                                                                |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| `options`   | Reads the definition's inputs.                                                                              |
| `files`     | Selects the files to count, in UTF-16 order, each with its language and whether it's a test.                |
| `counts`    | Reads and counts each file, skipping binary, oversize and unreadable ones.                                  |
| `languages` | Adds each counted file to its language's tally.                                                             |
| `entities`  | Draws an entity for each language with its counts, its tests' and its data, and up to 25 paths of evidence. |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Leave files out or classify them as tests after `files`; count a file toward
another group after `counts` (`Counted::language`); add to what a language's
entity shows after `languages` (`Tally::data`). Files a pass leaves out aren't
skipped: `metadata.skipped` tallies only the files the built-in couldn't count.
Items an extension adds use an ID prefix of its own, never the built-in's
(`language:`).

## Extending

A team's conventions are passes of its own. This one leaves out the team's
third-party sources, copied in under `third_party/`, after `files`, and after
`languages` counts each language's generated files and code (which the team's
generators mark with `.gen` before the extension) separately, as its tests are:

```rust
use projections_extractor_code_counts::{PASS_FILES, PASS_LANGUAGES, Pass, defaults};
use std::path::Path;

fn generated(path: &str) -> bool {
    Path::new(path).file_stem().is_some_and(|stem| stem.to_string_lossy().ends_with(".gen"))
}

fn without_third_party() -> Pass {
    Pass::new("without-third-party", |statistics| {
        statistics.files.retain(|file| !file.path.starts_with("third_party/"));
        Ok(())
    })
}

fn generated_code() -> Pass {
    Pass::new("generated-code", |statistics| {
        for tally in statistics.languages.values_mut() {
            tally.data.insert("generatedFiles".into(), 0.into());
            tally.data.insert("generatedCode".into(), 0.into());
        }
        for counted in statistics.counted.iter().filter(|counted| generated(&counted.path)) {
            let data = &mut statistics.languages.get_mut(&counted.language).unwrap().data;
            let files = data["generatedFiles"].as_u64().unwrap() + 1;
            let code = data["generatedCode"].as_u64().unwrap() + counted.lines.code;
            data.insert("generatedFiles".into(), files.into());
            data.insert("generatedCode".into(), code.into());
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_code_counts::main(
        defaults()
            .after(PASS_FILES, [without_third_party()])
            .after(PASS_LANGUAGES, [generated_code()]),
    )
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default and checks that each
language's generated counts are right, that the languages only the third-party
sources have are left out, and that every other language the built-in draws is
there, unchanged but for its generated counts, with the same metadata.

## Tests

```sh
cargo test -p projections-extractor-code-counts
```

The built-in's output, pinned on its fixtures and inputs, is
[`code-statistics`](../code-statistics/README.md#tests)' tests.
