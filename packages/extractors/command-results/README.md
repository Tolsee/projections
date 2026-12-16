---
description: "The core of command-output, public so a team composes its own conventions on top"
---

# Command results

`projections-extractor-command-results` is the core of the
[`command-output`](../command-output/README.md) built-in, public so a team can
encode its own conventions on top of it rather than fork it. The built-in is
this crate's default composition:

```rust
projections_extractor_command_results::extract(cx, projections_extractor_command_results::defaults())
```

An extension is a custom extractor in Rust: the same composition with passes of
its own, run as an extractor process by `main`:

```rust
fn main() -> std::process::ExitCode {
    projections_extractor_command_results::main(defaults().after(PASS_RUN, [without_build_stamp()]))
}
```

It uses the [Rust extractor SDK](../sdk/README.md). Add it from this repository
at the release of the Projections that runs it:

```toml
[dependencies]
projections-extractor-command-results = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
projections-extractor-sdk = { git = "https://github.com/githubnext/projections", tag = "v<version>" }
serde_json = "1"
```

## The core

- `read_commands(inputs)` reads `inputs.commands`: 1 to `MAX_COMMANDS` (16)
  commands with distinct IDs, each a `Command` (`Command::read`): its stable
  `id` (`is_stable_id`, `ID_PATTERN`), `label`, `presentation` (a
  `Presentation`, `Prose` or `Formatted`, the default) and `argv`, in that
  order; the first that isn't valid is the error.
- `run(cx, command)` runs a command in the revision's checkout without a shell,
  with the extractor's standard environment, the variables the definition grants
  and `ENVIRONMENT` (`NO_COLOR=1`, `TERM=dumb`), and returns what it printed. It
  needs trust; a command that exits nonzero or can't start is an error, and its
  stderr is a diagnostic.
- `check_output(id, output)` fails unless the output is at most
  `MAX_OUTPUT_BYTES` (256 KiB) of text: `is_control` is the test for the control
  characters that aren't (C0 controls other than tabs and line breaks, DEL and
  C1 controls).

## Passes

A `Pass` is a named step over the `Results` passes share: the extractor's
context (`cx`), the `commands` to run, what each printed in `captured` (each a
`Captured`: its `command`, its `text` and more `data` for its entity), and the
`entities`, `limitations` and more `metadata` drawn. `defaults()` is, in order:

| Pass       | What it does                                                                                                   |
| ---------- | -------------------------------------------------------------------------------------------------------------- |
| `commands` | Reads the commands the definition names.                                                                       |
| `run`      | Fails unless trusted, then runs each command in order and checks what it prints; the first failure stops them. |
| `entities` | Draws an entity for each output, `output:<id>`, with its text, presentation and data.                          |

Compose with `before`, `after`, `replace` and `without`, by pass name. A
composition that names a pass it doesn't have fails, naming the passes it has.
Add, leave out or change commands after `commands`; change what an output's text
is (`Captured::text`) or add to what its entity shows (`Captured::data`) after
`run`. An output a pass leaves out isn't drawn. Items an extension adds use an
ID prefix of its own, never the built-in's (`output:`).

## Extending

A team's conventions are passes of its own. This one, after `run`, takes out the
build stamp the team's CLI prints with its version (a `built:` line that changes
on every build and isn't the change a reviewer looks for), and shows how many
lines each output has:

```rust
use projections_extractor_command_results::{PASS_RUN, Pass, defaults};
use serde_json::json;

fn without_build_stamp() -> Pass {
    Pass::new("without-build-stamp", |results| {
        for captured in &mut results.captured {
            let kept: Vec<&str> = captured.text.split_inclusive('\n').filter(|line| !line.starts_with("built: ")).collect();
            captured.text = kept.concat();
        }
        Ok(())
    })
}

fn line_count() -> Pass {
    Pass::new("line-count", |results| {
        for captured in &mut results.captured {
            captured.data.insert("lines".into(), json!(captured.text.lines().count()));
        }
        Ok(())
    })
}

fn main() -> std::process::ExitCode {
    projections_extractor_command_results::main(defaults().after(PASS_RUN, [without_build_stamp(), line_count()]))
}
```

[`tests/extend.rs`](tests/extend.rs) is the built-in's extension conformance
test: it composes these passes on top of the default, with a stand-in for the
team's CLI, and checks that the version's output is without its stamp, that each
output shows its lines, and that every output the built-in draws is there,
unchanged but for those, with the same metadata.

## Tests

```sh
cargo test -p projections-extractor-command-results
```

The built-in's output, pinned on its inputs and edge cases, is
[`command-output`](../command-output/README.md#tests)' tests.
