---
description: "Python projects and the packages their lockfile resolves (graph/v0)"
---

# Python dependencies — `graph/v0`

Reads a Python project the way its package manager locked it: which projects
there are, what each declares, what the lockfile resolved each declaration to,
and what those packages depend on in turn, transitively. The result is the
dependency graph the `dependencies` renderer (part of the graph renderer)
presents, the same graph `workspace-dependencies`, `cargo-dependencies` and
`nuget-dependencies` draw for their ecosystems.

It reads `uv.lock`, `poetry.lock`, `pdm.lock` and pinned requirements files
straight from the revision's files. It runs no Python, installs nothing and does
not require `--trust`.

The built-in is composable: it is the default composition of the public
[`python-packages`](../python-packages/README.md) library's passes, and this
crate only describes it. A team's own package conventions (its private index's
packages, the owner each workspace member records in `[tool.<team>]`) are passes
it adds in a small custom extractor; see [Extending](#extending).

## Inputs

<!-- prettier-ignore -->
| Key | Meaning |
|---|---|
| `root` | Repository-relative project or workspace root. Default `"."`. The manifest, lockfile and requirements files are read relative to it. |
| `manager` | `uv`, `poetry`, `pdm` or `requirements`, overriding detection. |
| `requirements` | Requirements files (globs) relative to the root. Default every `requirements*.txt` in the root and `requirements/*.txt`. |

The project's subject is the `pyproject.toml`, a lockfile or the requirements
files at the root, whichever the revision has. A revision with none of them
(before the project was added) has no packages, its `presence` is `absent` and
`pyproject.toml` is its missing input; otherwise its `presence` is `present`.

## Manager

The files read are decided, in order, by `inputs.manager`; the one lockfile
present; of several, the one whose `[tool.uv]`, `[tool.poetry]` or `[tool.pdm]`
table the root `pyproject.toml` has (otherwise several lockfiles are an error
naming them); requirements files; and, with none of those, the manager the
manifest configures, without a lockfile. Requirements files are not read when a
lockfile is.

| Manager      | Lockfile                                      | Projects and declarations                                               |
| ------------ | --------------------------------------------- | ----------------------------------------------------------------------- |
| uv           | `uv.lock` version 1                           | The root and its `[tool.uv.workspace]` members; what uv locked for each |
| Poetry       | `poetry.lock` lock-version 1.x and 2.x        | The root's `pyproject.toml`                                             |
| PDM          | `pdm.lock` lock_version 4.x                   | The root's `pyproject.toml`                                             |
| requirements | Pinned requirements files, and the `-r` files | The root's `pyproject.toml`, if any, and each file's pins               |

## Projects

The root `pyproject.toml` names the project: `[project] name`, else
`[tool.poetry] name`. A uv workspace's members are the directories holding a
`pyproject.toml` that a `[tool.uv.workspace]` `members` glob matches and no
`exclude` glob does. A virtual workspace root (no name and nothing declared) is
not a project; requirements files without a `pyproject.toml` belong to an
unnamed root project.

A project declares:

- **`dependencies`**: PEP 621 `[project] dependencies`, else Poetry's
  `[tool.poetry.dependencies]` (without its `python` constraint), as Poetry 2
  reads them.
- **`optionalDependencies`**, one per extra listing it:
  `[project.optional-dependencies]`, or Poetry's optional dependencies and the
  `[tool.poetry.extras]` naming them.
- **`devDependencies`**, one per dependency group: PEP 735 `[dependency-groups]`
  (with `include-group` expanded), Poetry's
  `[tool.poetry.group.<name>.dependencies]` and `[tool.poetry.dev-dependencies]`
  (`dev`), PDM's `[tool.pdm.dev-dependencies]`, and uv's
  `[tool.uv] dev-dependencies` (`dev`).

Each project also records what it needs to run and build, from its own
`pyproject.toml`: `requires-python` (else Poetry's `python` constraint) as
`requiresPython`, and the PEP 517 and 518 `[build-system]` table's
`build-backend` as `buildBackend` and `requires` as `buildRequires` (sorted,
since their order means nothing). They are fields of the project rather than
relationships: nothing locks build requirements, and they aren't installed with
the project, so they aren't packages in the graph. A field the manifest doesn't
set is absent; a `[build-system]` table without `requires` (which PEP 518 makes
mandatory), or any of these of the wrong type, is an error. Raising
`requires-python` from `>=3.11` to `>=3.11.5`, switching the build backend or
adding a build requirement therefore modifies the project.

uv locks each member's requirements itself, so a member's declarations come from
`uv.lock` (its `dependencies`, `optional-dependencies` and `dev-dependencies`,
labelled with the `requires-dist` and `requires-dev` specifiers), and a virtual
root's dependency groups from its `[manifest]`. Requirement strings that name no
package (PDM's `-e file:///…`) are left out.

## Lockfiles

Each lockfile is parsed, not resolved by running the manager:

- **uv:** each `[[package]]` with its `dependencies` and
  `optional-dependencies`. A dependency that names a `version` (uv forks the
  resolution by Python version or platform) points at that copy.
- **Poetry:** each `[[package]]` with its `[package.dependencies]`; optional
  ones are installed only for an extra of `[package.extras]` that names them.
  Poetry doesn't record which of several locked copies of a name a dependency
  uses, so a dependency on such a name points at every copy, and the limitation
  says so.
- **PDM:** each `[[package]]` with its PEP 508 `dependencies`. PDM locks an
  extra as its own entry with the extra's dependencies and the package itself;
  those dependencies become the package's extra.
- **Requirements files:** each `name==version` (or `===`) line is a pinned
  package and a direct dependency of the root project, with its extras and
  marker; `-r` includes are read too, each file once. Requirements files record
  no graph, except where `pip-compile` or `uv pip compile` annotated each pin
  with what pulls it in (`# via httpx`, below the pin or, with
  `--annotation-style=line`, after it): there a pin the annotation says another
  pin pulls in is that pin's dependency, and only pins an input requires
  (`# via -r requirements.in`, `# via app (pyproject.toml)`) or nothing
  annotates are direct. Lines that don't pin one version (ranges, URLs, VCS
  references and `-e` editable installs) are listed in `metadata.skipped`;
  constraints (`-c`) and index options aren't requirements and are ignored.

The packages in the graph are those a project reaches. A package's extras are
followed only where a dependency in the graph requests them (`httpx[http2]` adds
`h2`); a project's own extras and dependency groups are always included.
Environment markers (`python_version < "3.11"`, `sys_platform == "win32"`) are
recorded on relationships but not evaluated: the graph is the lockfile's
universal resolution, every platform and Python version at once.

A declaration no lockfile entry resolves (a stale lockfile) points at a
`package:<name>` without a version and is listed in `metadata.unresolved`
(`[<owner>, kind, group or file, name]`), as is a package's dependency the
lockfile doesn't have (`[<package ID>, kind, extra, name]`). Without a lockfile,
declarations point at such packages and keep their declared ranges. A malformed
or unsupported lockfile is an error.

## Model

<!-- prettier-ignore -->
| Entity | `id` | `kind` | `data` |
|---|---|---|---|
| Project | `project:<normalized name>` | `project` | `path`; `version`, `requiresPython`, `buildBackend` and `buildRequires` from its manifest |
| Project without a name (the root) | `project-root` | `project` | as above; labelled `(project root)` |
| Workspace member without a name | `project:./<path>` | `project` | as above; labelled with its path |
| Package | `package:<normalized name>`, with a suffix for a copy beside a higher version of the name (below) | `package` | `version`, and `source` (the registry URL, `git+<url>` with the locked commit, or a local path) |

Names are normalized as installers compare them (PEP 503: lowercase, runs of
`-`, `_` and `.` as one `-`), so `Typing_Extensions` and `typing-extensions` are
one package; labels keep the name as written.

When a name is locked at several versions at once (uv forks the resolution by
Python version or platform), the highest version keeps `package:<name>`. Of each
other compatible line (the major version, or `0.<minor>`), the highest copy is
`package:<name>@<line>`, and the rest are `package:<name>@<version>`
(`@==<version>` when the version reads as a line, `0.1`), with `@<source>` added
where one version is locked from several sources. Dropping a fork for an older
Python or a lower version therefore renames no other copy.

Each declaration is a relationship of its kind from the project, with ID
`dependency:["<owner>","<kind>",("<extra, group or file>",)"<name>"]` (the owner
is the project's normalized name, `.` for `project-root`, `./<path>` for an
unnamed member), labelled with the declared specifier. Each reached package's
dependencies are `dependencies` relationships, and those its activated extras
add are `optionalDependencies`, with ID
`dependency:["<package ID>","<kind>",("<extra>",)"<name>"]` and the lockfile as
evidence. Where one ID would name several relationships (a dependency on every
copy of a name, or one name listed twice for different environments), identical
ones are one, the one to the copy with the plain ID keeps it, the others add
their target's ID, and those to one target under different conditions add their
marker too.

<!-- prettier-ignore -->
| `data` field | Meaning |
|---|---|
| `type` | The relationship kind. |
| `version` | The requested specifier, as written (`>=0.27,<1`, `^8.1`, `==2.32.3`); absent where the lockfile records none. |
| `resolved` | The locked version of the target, or the linked project's version (declarations only). |
| `extra` | The extra declaring it or adding it. |
| `group` | The dependency group declaring it. |
| `file` | The requirements file declaring it. |
| `extras` | Extras requested of the target (`["http2"]`). |
| `marker` | The environment marker, not evaluated. |

Identities never contain versions, so an upgrade changes data rather than
identity and compares as a modification.

`metadata` records the `manager`, the `lockfile` path and its `lockfileVersion`,
the `requirements` files read, `unresolved`, `skipped`, and `limitations`.
Entities and relationships are sorted by ID, so the same revision always
produces the same extraction.

## Extending

A team's packages follow conventions its package manager knows nothing about:
the private index its own packages are served from, the team that owns each
workspace member, recorded in `pyproject.toml` under a `[tool.<team>]` table of
its own. Add them as a pass of your own after `graph`, which can read the
project each project entity is drawn from (`database.project(id)`, with its
whole `pyproject.toml` as `document`) and the locked package behind each package
(`database.locked(id)`), or before it, to change what was read. The extension is
a custom extractor: a small Rust program that runs the library's `main` with the
default composition and your pass. It draws every project, package and
relationship the built-in draws, under the same IDs:

```rust
use projections_extractor_python_packages::{PASS_GRAPH, Pass, defaults};
use serde_json::json;

fn main() -> std::process::ExitCode {
    // Packages from the company's own index are its own.
    let internal = Pass::new("internal-packages", |database| {
        let internal: Vec<String> = database
            .entities
            .iter()
            .filter_map(|entity| entity["id"].as_str())
            .filter(|id| {
                database
                    .locked(id)
                    .is_some_and(|package| package.source.as_deref().is_some_and(|source| source.starts_with("https://pypi.example.com/")))
            })
            .map(str::to_owned)
            .collect();
        for entity in &mut database.entities {
            if entity["id"].as_str().is_some_and(|id| internal.iter().any(|known| known == id)) {
                entity["data"]["internal"] = json!(true);
            }
        }
        Ok(())
    });
    projections_extractor_python_packages::main(defaults().after(PASS_GRAPH, [internal]))
}
```

```json
{
  "id": "python",
  "extractor": {
    "command": ["cargo", "run", "--quiet", "--manifest-path", "tools/python/Cargo.toml"],
    "sources": ["tools/python"]
  },
  "renderer": "dependencies"
}
```

The [`python-packages` README](../python-packages/README.md) describes the core
(the manifest, lockfile and requirements readers and the graph), the passes, and
the complete example its extension conformance test runs, which also draws each
workspace member's owner.

## Tests

`tests/fixtures` holds a uv workspace (`uv-workspace`: a virtual root with a
dependency group that includes another, an excluded member, members depending on
each other and an extra requested of a dependency), a Poetry project (`poetry`:
an optional dependency behind an extra, a dependency group and an extra
requested of a dependency), a PDM project (`pdm`) and requirements files
(`requirements`: a `uv pip compile` output with `# via` annotations and a
hand-written file with an include, a range and an editable install). Their
lockfiles were written by uv, Poetry and PDM themselves with
`tests/fixtures/lock.mjs`, which also removes the index they resolved from.
`tests/lockfiles.rs` compares each with its golden `<fixture>.expected.json`;
regenerate them with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-python-dependencies`.

`tests/output.rs` pins the extraction (or failure) the built-in writes for each
fixture and input in `tests/fixtures/goldens`, byte for byte: each manager's
fixture, a workspace member as the root, chosen and missing requirements files,
a manager named or invalid, several lockfiles, a project without a lockfile or a
manifest, files a manager can't have written, and an absent revision.
