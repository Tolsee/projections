# Commands

```sh
projections explore                          # propose projections (VS Code's Explore view sweeps them)
projections explore --list --json            # the candidates, running nothing
projections explore --sweep --last 30        # each candidate on the last 30 changes, in the terminal
projections explore --sweep --all            # every candidate, not 5 per extractor
projections adopt prisma-schema --dry-run    # the definition and bookmarks it would write
projections help agents ci                   # how your coding agent adds the GitHub Action to your CI

projections init service-map                 # starter extractor, built-in graph renderer, agent skill
projections init service-map --renderer custom --comparator js   # add custom parts
projections init files --extractor repository-map --renderer graph
projections init services --command '["python3","collect.py"]'
projections check -p service-map --trust     # verify it end to end, renderer checks included
projections doctor                           # what this checkout needs, running nothing
projections prepare --trust                  # run the environment's prepare steps in the working tree
projections prepare --revision main --trust  # prepare the workspace for a commit
projections workspace list                   # the workspaces Projections keeps
projections workspace clean
projections help authoring                   # the guide to building a projection
projections help agents explore              # a prompt for a coding agent to follow

projections show -p files                    # the working tree, as accessible text
projections show main -p files --json        # one commit's saved extraction document
projections show -p files --png files.png    # also draw it with its renderer
projections show --all main                  # every projection main defines
projections show --from saved.json --png saved.png
projections show --from hand-made.json -p files --png made.png   # raw extractor output
projections list                             # definitions and execution policy, running nothing
projections serve --stdio --trust            # the Inspector's backend, which the VS Code extension starts
projections mcp                              # the agent tools, for a coding agent (an MCP server)

projections compare main -p files            # main compared with the working tree
projections compare main..HEAD -p files      # two revisions
projections compare main...feature -p files  # from the merge base, like a pull request
projections compare main..HEAD --all --json  # every projection, as a batch document
projections compare main..HEAD -p files --png change.png --mode side-by-side --theme dark --scale 2
projections bookmark list
projections bookmark run                     # every saved comparison
projections pr https://github.com/acme/service/pull/42

projections extractor list
projections extractor view repository-map
projections show HEAD -p services --trust --output /tmp/services.extraction.json
projections validate /tmp/services.extraction.json
```

- `explore` proposes built-in projections that fit this repository by matching
  Git-tracked files against each extractor's `detects` patterns, listing the
  files that suggested each candidate without writing anything. By default it
  prints the candidates along with instructions for trying them in VS Code
  (**Projections: Explore Repository**, whose Explore view sweeps them); pass
  `--list` to print only the candidates. Pass `--sweep` to run every candidate
  and defined projection across the last `--last N` (default 20, maximum 100)
  changes into the branch: its first-parent commits, each one change whether it
  is a merge commit or a squash merge, so a history that mixes the two is swept
  whole. When none of those commits ends with a squash merge's `(#N)`, as in a
  rebase-merged history, the sweep notes that each change is one commit rather
  than one pull request. Each revision is extracted using the working tree's
  definition with up to `--concurrency N` (default 2) extractors in parallel,
  and results are ranked best signal first: projections that changed on at most
  a quarter of changes (likely structural) appear ahead of those that changed
  more often, those that changed on four in five or more (likely noise), and
  those that never changed, followed by a summary of which are worth a look.
  Fewer than four changes aren't judged, unless the window holds four or more
  and they are all that touch its files. A change with a `presence` (it adds or
  removes what a projection describes, or lacks it on both sides) isn't judged,
  adopt bookmarks it last, and the JSON row counts them. Of the rest, a
  `versionOnly` change doesn't count and a `bot` change counts a quarter
  ([Ranking](../design/onboarding-loop.md#sweeps)). An extractor that can show
  several projects in one picture is proposed once for all of them (a monorepo's
  TypeScript packages are one `typescript-public-api` candidate, listing them in
  `basis.packages`). One that reads one project or file at a time is proposed
  once per project, and the sweep tries only the 5 of an extractor's candidates
  whose files the most of the swept changes touched, a count from `git diff`
  alone; it lists the rest as not swept with their counts. `--all` sweeps every
  candidate. Use `-p ID` to narrow the sweep, and `--json` to print the
  `projections.sweep` document with `botChanges`, each change's `author` and
  `bot`, and each ready projection's `signal` (listed in
  [Quick start](../setup/quick-start.md#step-2-explore-your-repository)),
  `changed`, `bots`, `versionOnly` and `failed` counts, `touched` for a capped
  extractor's candidates, and `notSwept` (each left-out candidate's
  `projection`, `extractor` and `touched` count); the text says `failed 13/20`.
  That document comes only when the sweep ends, which can take many minutes in a
  large repository; `--json-lines` writes the sweep as JSON Lines while it runs
  instead, each line flushed as soon as it's finished, so a stopped or killed
  sweep leaves the lines for what it finished. Discard a last line that doesn't
  end in a newline: a sweep killed while writing it can leave it cut off. A
  sweep whose reader goes away stops and fails. Each line has a `type`: `start`
  (the `changes`, `botChanges`, `notSwept` and `notes`), `cell` (one projection
  on one change), `projection` (a candidate once finished: at once when it can't
  run, else after its last change, with its counts and `touched`; one that
  stopped on timeouts comes as `timedOut` once the sweep ends) and finally
  `summary` (the `--json` document). `--json` stays one document for the tools
  that read it. While running, the sweep writes progress to standard error (one
  line per change when stderr isn't a terminal). In a shallow clone, it says how
  many changes history lacks and suggests `git fetch --unshallow`. On a busy
  repository, where the last 100 changes may span only hours, pass `--since`
  with a date (`2026-11-01`) or duration (`30d`, `2w`, `3m`) to sweep `--last N`
  changes spaced evenly since then. The sweep notes where the window starts
  (resolved once) and how many changes it held. At the end, it prints how many
  extractions failed and the first reason, exiting nonzero if all failed.
  Projections that run repository code are skipped unless `--trust` is passed.
- `adopt ID...` writes definitions for the chosen explore candidates into
  `.github/projections/ID/projection.json` (or `.projections/` if in use, never
  overwriting an existing file) and adds the `--bookmarks N` (default 3) changes
  where each moved the most to `.projections-bookmarks.json`. It finds them by
  sweeping `--last N` changes (spread across `--since` when given), defaulting
  to each one's latest finished sweep's, or the last 20, and writes the sweep's
  progress to standard error as `explore --sweep` does. It reuses the latest
  `explore --sweep` results for each pure projection (one whose extractions
  depend only on the repository's files) whose definition digest, change (the
  commits before and after) and CLI version still match, sweeping only the rest
  (environmental and observed projections are always swept), and notes what it
  reused on standard error and in `--json` output's `notes`. Each
  `explore --sweep` keeps its results (each cell's status and counts, never the
  extractions; failed cells aren't kept, so they are retried) in the per-user
  cache as `sweeps/<repository>.results.json`, replacing those of the
  projections it swept: at most 100 changes each, and none over 16 MiB. Deleting
  it is always safe. It skips a change too large to read and bookmarks the next
  most changed instead: one that changed more than 200 items, or whose picture
  would have more steps than a renderer may declare (`rendererLimits.steps`,
  1,000) or draw more items than a host can filter (`rendererLimits.filterIds`,
  20,000). Each skipped change is reported on standard error and, with `--json`,
  in `skipped` as `{projection, change, changes, reason, message}`, where
  `reason` is `changes`, `steps` or `items`. Pass `--dry-run` to preview the
  files without writing them.
- `init [ID]` scaffolds a new projection, adds parts to an existing one, and
  writes or updates the agent skill (`projections/SKILL.md`, placed in whichever
  skills directory already holds it, otherwise whichever of `.agents/skills`,
  `.claude/skills`, or `.github/skills` holds the repository's own skills, and
  otherwise `.agents/skills`; override with `--skills-dir DIR`, skip with
  `--no-skill`, or add to `.claude/skills` for Claude Code with `--claude`—see
  [agent skills](../setup/agent-skills.md)), printing where it wrote. A new
  projection gets a starter extractor matching the project's toolchain (Node
  when the root has `package.json`; Python for `pyproject.toml`,
  `requirements.txt`, `setup.py`, or `Pipfile`; Go for `go.mod`; Swift for
  `Package.swift`; else `--language`) and the built-in `graph` renderer. Pass
  `--extractor ID` or `--command ARGV_JSON` to use a built-in extractor or an
  existing command instead, `--renderer NAME` to pick a built-in renderer,
  `--renderer custom` to scaffold a renderer package (TypeScript, Vite, React,
  the renderer SDK, and kit) in `ID/renderer/`, or `--comparator custom` to
  scaffold a starter comparator file, `ID/comparator.yaml`, and its tests. For
  an existing projection, only the requested parts are added and only their
  definition fields are updated. Calling it without `ID` writes only the skill.
  It never overwrites existing projection files and never runs code. Because
  `@githubnext/projections-sdk` isn't published to npm yet, custom renderers
  depend on the tarball attached to this CLI's GitHub release by URL; setting
  `PROJECTIONS_RENDERER_PACKAGES=DIR` installs it from an `npm pack` tarball in
  `DIR` (for instance, one built from a Git submodule) and a development build
  from a clone from its `dist/dogfood/`, by a relative `file:` path (a tarball
  outside the repository is copied into the package's `vendor/` first).
- `migrate` moves flat-layout projections into folders (`--dry-run` previews).
- `check [-p ID]...` verifies projections end to end (all projections defined in
  the working tree by default). It confirms that the definition is valid, the
  working tree extracts cleanly, and a rerun produces the same extraction up to
  declared `volatile` fields and their tolerances (judged by the Engine's
  `vary`; unexpected variation warns and names the differing items and fields,
  `--strict-determinism` turns that warning into a failure, and `observed`
  extractions aren't rerun; reworded generated values from an equal basis are
  expected variation with a note to reuse them via the
  [generation store](caches.md#generation-store), while a `pure` definition that
  produces generated values warns). It also checks that any declared scope holds
  when extracting only the scope (see [Scopes](execution.md#scopes)), that a
  custom extractor produces the same result when run from a copy containing only
  the definition's own files—warning if it reads files beside itself, which
  comparisons always take from the definition revision on both sides (see
  [Definitions and execution](execution.md#exact-source-and-explicit-execution))—and
  that a custom extractor's `data` doesn't embed fields that change when
  unrelated items change (warning on counts or lists of external items like
  `fileCount` or `importers`, or line numbers, unless read by the definition or
  declared volatile, since they mark items modified unnecessarily). Finally, it
  compares `HEAD` against the working tree using the working tree's definition,
  runs any comparator tests beside a custom comparator file
  (`comparator.test.yaml`, with `--update` to rewrite snapshots and `--coverage`
  to report exercised functions, expressions, and branches—see
  [Comparator tests](stdio-backend.md#comparator-tests)), checks that a custom
  renderer's bundle is built and newer than its sources, and runs the standard
  renderer checks in a headless browser against the working tree, the comparison
  (formatted per the definition's `presentation`), and a custom renderer
  package's `scenarios.json`. Each check reports `pass`, `fail`, `warn`, or
  `skip` in plain words, and the command exits nonzero if any check fails. Pass
  `--png FILE` to also render the single projection's working tree (failing only
  that step if the file already exists), `--from FILE` to check a saved or raw
  extraction for that projection without extracting or comparing, `--no-render`
  to skip the browser checks, `--parity REV` to compare a local extraction
  against CI's (see [CI artifacts](caches.md#ci-artifacts-as-a-source)), or
  `--json` to print the `projections.check` document.
- `doctor [-p ID]...` inspects what this checkout needs to run its projections:
  the Git checkout, commits and clone, definition validity, the environment
  (what is declared, what the working tree has prepared, stale steps, and
  missing tools), the active workspace strategy and why it was chosen, each
  extractor's program and files, variables that locate its toolchain (such as
  `RUSTUP_HOME` or `JAVA_HOME`) that are set in your shell but not granted in
  `execution.environment`, custom renderer bundles (and running dev servers),
  comparator files, tracked paths this platform can't write to disk (naming each
  one; see [Execution](execution.md)), the agent skill, and an available browser
  for images and checks, what `explore` says an adopted proposal still needs,
  and Node package managers missing. It never runs repository code or modifies
  files, exits nonzero if anything is missing, and supports `--json` for the
  `projections.doctor` document.
- `prepare` runs the environment file's prepare steps in the working tree—or,
  with `--revision REV`, in the workspace for that commit. Each step runs only
  if its key files changed since its last run there or an earlier step ran
  (`--force` reruns all steps; `--step ID` selects specific ones). Requires
  `--trust` and supports `--json` for the `projections.prepare` document. See
  [Environments and workspaces](environments.md#environments-and-workspaces).
- `workspace list` and `workspace clean` inspect the workspaces Projections
  keeps for toolchain extractions of other commits and delete unused ones.
- `show [REVISION]` runs a projection's extractor on a single revision (the
  working tree by default) and prints the result. Specify the projection with
  `-p ID` (optional if the revision defines only one) or use `--all` to show
  every defined projection. A revision without it uses the working tree's
  definition, with a note; `--definition-revision REV` applies another's. With
  `--from FILE`, `show` renders a saved extraction or comparison without running
  an extractor; combined with `-p ID` (which a saved document must be of),
  `FILE` may also be raw extractor stdout (even hand-written), which the working
  tree's definition normalizes, digests, and validates. Pass `--png FILE` to
  also render an image (see [Images](#images)).
- `compare <BASE>[..<HEAD>]` extracts both revisions using one definition, runs
  the comparator, and prints the comparison. Passing a single revision compares
  it with the working tree; `<BASE>...<HEAD>` starts at their merge base; an
  empty side defaults to `HEAD`, as in Git. Use `-p ID` for one projection or
  `--all` for every one either revision defines. `--definition base|head`
  chooses which revision's definition and component code apply to both sides,
  and `--definition-revision REV` picks another revision (`working-tree` tests
  uncommitted projection code on real history). When neither revision defines
  the projection (as right after `adopt`), the working tree's definition
  applies, with a note. To compare saved extractions without extracting, pass
  `--before-extraction FILE --after-extraction FILE [--comparator FILE]`.
  `--png FILE` also renders an image.
- `list` prints the validated definitions at `--revision` (working tree by
  default) along with `requiresTrust` and `rendererRequiresTrust`, without
  running any code. `defaults` indicates when the working tree has no authored
  definitions and the built-in default (`workspace-dependencies`, when the root
  has a `package.json`) applies; without one there are no projections, and the
  text output points to `projections explore` and `projections init`. Once you
  author projections, the default disappears from `list` but remains addressable
  by ID (`-p workspace-dependencies`) unless a definition reuses that ID.
  Invalid definition files never hide valid ones: `invalid` lists each with its
  `path` and `diagnostics` (including the field's `pointer` and `location`,
  `{path, line, column}`), text output prints
  `id: invalid: path:line:column: message`, and the command exits nonzero.
- `serve --stdio` runs the Inspector's JSON-RPC backend over standard input and
  output (with no port or listener) for editor extensions such as VS Code. It
  serves the live working tree by default, a saved extraction, comparison, or
  pull request review with `--document FILE` (running nothing), or scenario
  fixtures for renderer and comparator development with `--fixtures` (see
  [Stdio backend](stdio-backend.md)). Pass `--trust` to allow repository code.
- `mcp` exposes Projections' [agent tools](agent-tools.md) as a Model Context
  Protocol server over standard input and output for coding agents like GitHub
  Copilot CLI, Claude Code, or any other MCP client. Pass `--trust` to allow
  running repository code and writing outside an explore session.
- `bookmark list` and `bookmark run [ID]...` list or run saved comparisons from
  `.projections-bookmarks.json` (running all of them by default as a batch).
  Each bookmark uses its base revision's definition, falling back to the working
  tree's definition with a notice if neither revision defines the projection (as
  with a bookmark created before the projection existed). Override with
  `--definition base|head` to insist on one side, or `--definition-revision REV`
  to apply a single revision's definition to every bookmark.
- `pr NUMBER|URL` runs an untrusted review of an existing GitHub pull request;
  see [Untrusted pull request review](pull-requests.md).
- `extractor list` and `extractor view ID` list built-in extractors and show
  each one's inputs, schema, renderer, execution policy, and definition
  template.
- `validate FILE|-` validates a saved extraction, comparison, or scenarios
  document (`-` reads from standard input). Pass `--json` for structured output
  or `--quiet` to suppress output. Custom comparator comparisons are only
  reproduced when you supply `--comparator FILE`; otherwise the output records
  `"reproduced": false`.
- `help [COMMAND|TOPIC]` shows help for a command, `help authoring` prints the
  projection authoring guide (the same text as the agent skill), and
  `help agents [NAME]` prints the bundled coding-agent prompts (`explore`,
  `create-projection`, `ci`, `install`, matching `docs/agents/*.md`).
- `licenses` prints the license and third-party notices for everything bundled
  in the executable.

Every command accepts `-C DIR` (`--directory`) pointing to any directory inside
a Git checkout and resolves its top level automatically, so commands work from
subdirectories even without the flag. Commands that run extractors also accept
`--trust` and the container isolation options. Because every working tree
records the commit it is based on, the repository must have at least one commit.

Commands that extract also share `--no-cache` (bypass the
[extraction cache](caches.md#extraction-cache)), `--ci` and `--artifact DIR`
(reuse [CI artifacts](caches.md#ci-artifacts-as-a-source)), `--in-place`
(extract a commit matching the checkout's `HEAD` in place even when untracked
files exist, as in CI), `--workspace STRATEGY` (see
[Environments and workspaces](environments.md#environments-and-workspaces)), and
`--regenerate` (recompute [generated values](caches.md#generation-store) instead
of reusing stored ones). `serve --stdio` and `mcp` accept the same options.

## Errors

When a command fails, it writes an error message and next steps to stderr and
exits with status 1, or 2 for an invalid command line or input file (`--from`:
`INVALID_INPUT`). Extractor failures include the exit status and stderr; invalid
extractions list every issue with its error code and JSON pointer. When `--json`
or `--output` is set, failures also print a `projections.error` document to
stdout so scripts and agents can handle them programmatically:

```json
{
  "format": "projections.error",
  "version": 0,
  "error": {
    "code": "INVALID_EXTRACTION",
    "message": "...",
    "hint": "Fix what each diagnostic names (path is a JSON pointer into the extraction), then run again.",
    "diagnostics": [
      {
        "severity": "error",
        "code": "UNKNOWN_ENDPOINT",
        "path": "/relationships/0/to",
        "message": "..."
      }
    ]
  }
}
```

The `code` field is one of `TRUST_REQUIRED`, `EXTRACTOR_FAILED` (with `stderr`),
`INVALID_EXTRACTION`, `INVALID_INPUT`, `INVALID_DEFINITION`, or `ERROR`. Failed
processes are identified by filename (or extractor ID for built-ins), never by
the absolute path they ran from. The Inspector and VS Code extension surface the
extractor's own error once—picking the key stderr line (an `Extractor <id>:`
message, the first `Error:`-style line, the last line of a Python traceback, or
a Rust panic message) without source excerpts—while tucking the full stderr
under **Raw output**.

## Output

By default, `show` and `compare` output accessible plain text without colors,
ASCII art, or symbols that depend on sight. `show` groups entities by kind and
lists each entity's outgoing relationships beneath it. `compare` prints both
revisions, the comparator and definition digest, any definition notices, status
counts, and each step in order with its changes (`Added`, `Removed`, `Changed`,
`Renamed`, `Split`, `Merged`) and summaries.

Pass `--json` to print the structured document instead: `projections.extraction`
(version 0), `projections.comparison` (version 0), or—for `--all` and
`bookmark run`—`projections.batch` (version 0). Every command's `--json`
document names its kind in `format` and its version in `version`, and has a
published schema: the saved documents' and, for the rest,
`https://schemas.projections.githubnext.com/cli/<name>/v0.json` (see
[the schema reference](../reference/schemas/README.md)). The exceptions are
`validate --json`, whose `format` names the validated document, and a `view`
command the viewer refused, which prints `{"error": …}`. Pass `--output FILE` to
write that JSON to a new file (never overwriting an existing one),
pretty-printed with two-space indentation (falling back to compact JSON only if
needed to fit the size limits) and printing nothing to stdout. Comparison
documents include definition notices in `notices` (omitted when empty), as do
batch items; in JSON modes, notices are also echoed to stderr as
`projections: note: ...`.

If a declared input (a file, folder, or glob named in a built-in's `inputs`)
does not exist at a revision, the built-in produces an empty extraction and
records the path in `missingInputs` instead of failing. In a comparison,
`compare` notes the missing input, and its contents show as added or removed.
When that side's subject is absent (`presence: "absent"`, or inferred for an
empty extraction that omits it), the notice says the change adds or removes it
("`ci.yml` is new at `d0c4770e` …"), and one line replaces the status counts
("Added in this change: 7 items."). `show` says when the projection has nothing
to show. `check` still fails its extraction step; when the subject is absent, it
says the projection describes nothing there. An input file that exists but fails
to parse remains an error.

## Images

Pass `--png FILE` to `show` or `compare` to save a PNG of what the Inspector
renders, for READMEs, pull request comments, or anywhere that shows images but
can't run a renderer. Text (or JSON) output still prints as usual:

```sh
projections show -p files --png files.png                          # the working tree
projections show v1.2.0 -p files --theme dark --png files.png      # one revision
projections compare main...feature -p files --png change.png       # the renderer's default mode: its diff, when it has one
projections compare main..HEAD -p files --progress 0.5 --png mid.png
projections compare main..HEAD -p files --mode side-by-side --png pair.png
projections compare main..HEAD -p files --mode animated --png head.png # animated, at the head (progress 1)
projections show --from saved.comparison.json --png saved.png
projections show --from saved.comparison.json --side after --png head.png
projections show -p files --frame none --png bare.png             # the renderer's content alone
```

By default, the PNG renders as a single rounded card with a hairline border: the
renderer's content at the top, followed by its legend and summary bar separated
by hairlines. The area outside the rounded corners is transparent with a pixel
of breathing room around the card, so it blends cleanly onto any background,
including GitHub's light and dark READMEs. Card surfaces, borders, and rules
follow `--theme`; for a README, draw both with `--theme light,dark` and switch
between them using `<picture>` and `prefers-color-scheme`.

<!-- prettier-ignore -->
| Option | Default | Meaning |
|---|---|---|
| `--png FILE` | | Path of the PNG to create. Never overwrites an existing file. All other image options require this, `--apng` or `--frames`. |
| `--apng FILE` | | Comparisons only (instead of `--png`): captures the animated playback as the viewer loops it back and forth at 1× speed and writes it to the new animated PNG `FILE`, which loops forever (see animations below). |
| `--frames DIR` | | Comparisons only (instead of `--png`, and together with `--apng` if you like): captures the same playback as PNG frames in the new directory `DIR`, for other formats or your own encoder (see animations below). |
| `--fps N` | `12` | Used with `--apng` and `--frames`: sampling rate from 1–60 frames per second. |
| `--theme light\|dark` | `light` | Host theme passed to the renderer. `light,dark` draws both, each at `FILE`'s name with the theme before its extension (`files.light.png`, `files.dark.png`): laid out and sized once, the second is the first redrawn in its theme, the same size, rather than drawn from scratch. |
| `--frame card\|none` | `card` | `card` wraps the renderer's content, legend, and summary bar in a rounded card with transparent corners. `none` outputs the renderer's content edge to edge and opaque for embedding in your own frame. Either way the image is sized as below. |
| `--matte COLOR` | | Card frame only: fills outside the rounded corners with `#rgb` or `#rrggbb` instead of transparency, for image formats without alpha (see animations below). |
| `--width N`, `--height N`, `--max-width N`, `--max-height N` | the content's | The image's exact width and height, or the most they are, in CSS pixels (64–4096), including the card's border; one per axis. Content smaller than an exact size sits where its renderer puts it (graphs centred, tables at the top); larger content is scaled down to fit (see sizing below). |
| `--scale N` | `1` | Device pixels per CSS pixel (0.5–4); use `2` for high-density displays. |
| `--mode animated\|side-by-side\|diff` | the renderer's default | Comparisons only. Without `--mode`, it defaults to the mode the Inspector opens in: the renderer's diff if it supports one, otherwise side by side. Choosing an unsupported mode fails and lists the available modes. |
| `--progress 0..1` | `1` | Animated comparisons only (implies `--mode animated`): transition progress, from 0 (base) to 1 (head). |
| `--side before\|after` | | Comparisons only: renders a single side as an extraction using the renderer from the comparison's definition (so a pull request's head is drawn by the base's renderer). |
| `--browser PATH` | | Path to the browser executable (see below). |
| `--timeout SECONDS` | `60`, plus a second for every five entities (at most 600) | Maximum time the renderer has to finish painting. |

**Sizing.** Like CSS, `--width` and `--height` set the size and `--max-width`
and `--max-height` cap it; unlike a web page, an image you don't size hugs its
content (up to 4000 × 4096 CSS and 8192 device pixels), and content too big for
its box is scaled down, with a warning below 60%, rather than overflowing. Sizes
are the card's border box; `--scale` is the device pixel ratio. Content filling
any width (tables) gets 1280. The summary bar widens it up to 1280, then wraps.
`--apng` and `--frames` are one size for every frame; `--entity` keeps 1280×800.

On `show`, `--from FILE` renders a saved extraction or comparison without
running any extractor; `--definition`, `--trust`, and the container options
behave as usual. `projections check --png FILE` renders a projection the same
way, 1280 pixels wide and at most 800 tall.

**Animations.** `--apng FILE` captures an animated comparison exactly as the
viewer loops it at 1× speed (forward from base to head, a hold, backward, and a
hold, with direction-specific motion, pacing, and per-step holds) as one looping
animated PNG: each hold is one frame with its full duration, starting at the
base hold, and both endpoints omit change highlighting. It keeps full color and
alpha, so the rounded card sits cleanly on any background, and plays in browsers
and on GitHub; other viewers show its first frame. Repeated frames join, and
later frames hold only the region that changed.

```sh
projections compare main..HEAD -p files --theme dark --scale 2 --apng change-dark.png
```

`--frames DIR` writes the same playback (with `--apng`, from one capture) as
`000.png`, `001.png`, … and `frames.json` (each frame's `file`, `progress`,
`direction`, and `durationMs`). ffmpeg is optional, for other formats. GIF's
binary transparency fringes rounded corners, so give it a `--matte` matching the
page and theme (`#0d1117` for GitHub's dark theme) and a palette:

```sh
projections compare main..HEAD -p files --theme dark --matte '#0d1117' --frames frames
node -e 'const {frames} = require("./frames/frames.json") // the last file again keeps its duration
for (const f of frames) console.log(`file frames/${f.file}\nduration ${f.durationMs / 1000}`)
console.log(`file frames/${frames.at(-1).file}`)' > list.txt
ffmpeg -f concat -i list.txt -vf 'split[a][b];[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse=dither=none' -loop 0 change-dark.gif
```

`--scale` applies inside the renderer's frame as well, so `--scale 2` produces
crisp text for high-density displays.

**Browser.** The CLI does not bundle a browser. Instead, it drives an installed
Chrome, Chromium, or Microsoft Edge headlessly over the Chrome DevTools Protocol
using a lightweight built-in client. It looks for a browser in this order:
`--browser PATH`, the `PROJECTIONS_BROWSER` environment variable, the first
match on `PATH` among `google-chrome`, `google-chrome-stable`, `chromium`,
`chromium-browser`, `microsoft-edge`, `msedge` (plus `chrome.exe` and
`msedge.exe` on Windows), and finally standard install paths
(`/Applications/*.app` on macOS, Program Files and local AppData on Windows,
`/opt/google/chrome` on Linux). If none is found, the command fails and mentions
`--browser`. GitHub-hosted runners include Chrome out of the box.

**Running as root.** The browser keeps its sandbox unless you turn it off, and
Chrome refuses to launch as root (such as inside a container) with its sandbox
on. Run the command as a regular user where you can. Where you can't, opt in
with `--browser-no-sandbox` (on `check` and on `--png`) or by setting
`PROJECTIONS_BROWSER_NO_SANDBOX=1`, which every command that starts a browser
reads, including `serve` and the MCP server. The CLI never turns the sandbox off
on its own, and prints a warning when it does. The trade-off: with the sandbox
off, a custom renderer from the repository still runs in its sandboxed frame,
but without the browser's process isolation, so a renderer that exploits a
browser bug reaches the machine with the rights of the user running projections
(root, here). Turn it off only where the container or virtual machine is itself
the isolation, and pair it with `--trust` only for code you have reviewed.
`projections doctor` warns if run as root, or when the variable is set.

The browser launches with a clean temporary profile, no extensions, sync,
first-run UI, or background networking, and blocks DNS resolution for every host
except `127.0.0.1`. On Unix it communicates over `--remote-debugging-pipe` (file
descriptors 3 and 4) without opening a port; on Windows, where extra descriptors
cannot be passed, it binds an ephemeral loopback port recorded only in the
private profile. The browser runs in its own process group (Unix) or Job Object
(Windows) and is shut down cleanly—along with its child processes and temporary
profile—on success, failure, or Ctrl+C.

Across all processes for a user, at most two browsers launch at the same time:
each launch holds one of two lock files in `browser-launches/` inside the cache
directory until its DevTools connection responds. This staggers parallel test
runs or concurrent sessions so macOS doesn't abort simultaneous launches. If a
browser is killed by a signal before responding, the CLI retries launching it
once. A single `check` run reuses one browser across every projection's renderer
checks and image, and the Inspector service keeps its thumbnail/screenshot
browser alive for 30 seconds after each render; every render still uses an
isolated browser context so no state leaks between them.

**What is rendered.** The CLI computes the document identically to `show` or
`compare`, then opens the Inspector's mountable bundle at the reserved origin
`https://projections.invalid` with no listening server. Using the DevTools Fetch
domain, the CLI intercepts every request from the page, its Workers, and its
renderer frames and answers them in-process (serving the page, Inspector assets,
and the Inspector service in document mode for `/api/`, `/renderers/`, and
`/custom-renderers/`). The chrome-free snapshot page validates the document with
the shared Engine and renders it through the host stage—legend included—under
the Inspector's normal policies: built-in renderers come from the executable and
run inside `sandbox="allow-scripts"` frames with a strict content security
policy (no network). Custom renderers are served from their definition revision
under the same [trust rule](../contracts.md#trust) as the Inspector: a custom
renderer is repository code and requires `--trust` (also accepted with `--from`
and `--before-extraction`, where it authorizes only the renderer); without
`--trust`, the CLI falls back to the built-in renderer for that schema and notes
it on stderr. Custom comparator comparisons are displayed as computed once both
extractions pass verification.

**Same input, same image.** The snapshot page signals readiness only after every
pane has acknowledged painting the requested progress (via the renderer's
`rendered` message), fonts have loaded, and two additional frames have elapsed
with playback paused. Rendering runs in software with a fixed viewport and
scale, sRGB color, no font hinting or subpixel text, hidden scrollbars, reduced
motion, the `en-US` locale, and UTC. The CLI then captures screenshots until two
consecutive frames are identical (printing a note if a renderer never settles).
Two renders of the same document with the same browser and fonts match in
dimensions and pixels, aside from minor one-level anti-aliasing variations
Chrome's software rasterizer occasionally produces on rounded corners across
launches; different machines, browser versions, or system fonts can vary more.

**Not SVG.** Image output is raster-only. Because renderers are untrusted code
running inside sandboxed frames, an SVG they emit could contain scripts,
external references, or markup that escapes its frame. Safe vector export would
need a sanitizer and a dedicated vector renderer contract, which is future work.

## HTML pages

For an interactive page, pass `--html FILE`: see [HTML pages](html-pages.md).
