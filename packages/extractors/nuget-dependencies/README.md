---
description: The resolved NuGet package graph (graph/v0)
---

# NuGet dependencies — `graph/v0`

The resolved package graph, direct and transitive, presented by the graph
renderer's
[`dependencies` view](../../renderers/graph/README.md#dependency-graphs).

- `assetsPaths`: array of `project.assets.json` paths in the revision, read
  without trust. Git-ignored files aren't part of a revision, and one a checkout
  has on disk but Git ignores fails, naming it.
- If omitted, the extractor requires trust and restores each revision:
  `dotnet restore <project> -p:RestoreRecursive=false -p:MSBuildProjectExtensionsPath=<private folder>/`
  for every `.csproj`, `.fsproj` and `.vbproj` of the revision (or the
  `projects` array), with `dotnet` (default `dotnet`) and the repository's NuGet
  configuration. Each restore writes only its own project's assets, outside the
  checkout; the environment and packages folder follow the
  [.NET support](../dotnet-support/README.md) rules. A Windows-only project (a
  `-windows` target framework, `UseWPF` or `UseWindowsForms`) that the SDK
  refuses off Windows (`NETSDK1100`) is restored again with
  `-p:EnableWindowsTargeting=true`, so its packages are read on Linux and macOS
  too. Only that project gets the property, since it makes a restore download
  the Windows targeting packs, which an offline cache or private feed may lack.
  A project is skipped when it needs a .NET workload the installation lacks
  (MAUI, Android or iOS, reported as `NETSDK1147` or `NETSDK1139`), restores
  from a package feed that can't be reached or refuses access (`NU1301` or
  `NU1801`, or a 401, 403 or 407 response), such as a sample's private feed, or
  is Windows-only and fails even with `EnableWindowsTargeting` (it overrides the
  property, or its feeds lack the targeting packs). Any other project whose
  restore fails, writes no assets or logs an error is skipped too, such as one
  that restores only with properties its build passes (`NU1015` for a version
  from `$(RELEASE_VERSION)`, or no assets when it imports the SDK only if
  `$(SDKToUse)` is set). The extraction's limitations name it and its first
  error, without any credentials in a feed's URL and with the checkout's paths
  made relative to the project; the extraction fails only when every project is
  skipped. `explore` adds a configuration need naming the projects whose package
  version is an unset environment-variable-style property or whose every SDK
  import is conditional on properties nothing in the repository sets.

Consumes NuGet assets schema versions 3 and 4. Project entities are identified
by the project file's path, relative to the project examined: the restored
project, or for imported assets the longest end of `project.restore.projectPath`
(from any machine, either separator) that is a file of the revision, else (or
when several assets files record it) the assets file's path. Their label is
`project.restore.projectName`; projects that share it (case-insensitively), such
as the same `AssemblyName` or file name in different directories, add the fewest
trailing directories of their paths that tell them apart (`Core (src/Core)`,
`Core (test/Core)`), or their whole path, and `data` holds the `name` and
`path`. Each target framework / runtime identifier has its own resolved package
and project-reference entities, identified by project path, target and lowercase
package ID (NuGet IDs are case-insensitive). A project-reference links to the
project file its `msbuildProject` (else `path`) names, relative to the
referencing project, else to the only project with its name. The resolved
version is package data, not part of the ID, so a version bump is one modified
package. Edges preserve target membership, direct package dependencies, direct
project references (the project-type entries of each framework's
`projectFileDependencyGroups`) and transitive dependencies using the resolved
versions in `targets`, not version-range guesses. Restore paths, cache
directories and absolute project paths are excluded. Imported assets must come
from a successful, up-to-date restore.

NuGet v4 (SDK 10.0.300+) uses framework **aliases** as target/project-framework
keys and adds each framework's normalized `framework` name. Aliases and RID
variants remain separate graph identities even when they normalize to the same
framework; target entities retain the normalized name in `data.framework`.
Package identities and resolved dependency records retain the v3 layout.
Compatibility was checked against NuGet.Client's
[v4 aliasing change](https://github.com/NuGet/NuGet.Client/commit/fbcb61756ab3090b13f2909ebc5fe2177b356c82)
(`LockFileBuilder`, `LockFileFormat`, and `PackageSpecWriter`) and is covered by
an alias/RID regression fixture. V4 inputs missing the normalized framework
field, and unknown versions such as v5, are rejected. The native test uses the
selected SDK without pinning SDK 8, so CI can exercise either supported format.

Shared input, path and trust rules for native ecosystem extractors are in
[the extractors overview](../README.md#ecosystem-extractors).

## Extending

The built-in is the default composition of the [`nuget`](../nuget/README.md)
library's passes (`assets`, `graph`, `limitations`), so a team composes its own
conventions on top rather than fork it. A pass before `graph` can leave projects
out (test or sample projects) or add some, from their typed assets
(`Project::name`, `Project::targets`); a pass after it can draw what the team's
conventions mean, such as which team owns a package, under ID prefixes of its
own. The extension is a custom extractor: a small Rust program that runs the
library's `main` with the default composition and its passes:

```rust
use projections_extractor_nuget::{PASS_GRAPH, Pass, defaults};

fn main() -> std::process::ExitCode {
    let shipped = Pass::new("shipped", |dependencies| {
        dependencies
            .projects
            .retain(|project| !project.name().is_ok_and(|name| name.ends_with(".Tests")));
        Ok(())
    });
    projections_extractor_nuget::main(defaults().before(PASS_GRAPH, [shipped]))
}
```

The [`nuget` README](../nuget/README.md) describes the core (importing and
restoring assets, and their typed facts), the passes, the built-in's IDs, and
the example its extension conformance test runs.

## Tests

`tests/output.rs` pins the extraction (or failure) the built-in writes for each
fixture and input in `tests/fixtures/goldens`, byte for byte: imported assets
(versions 3 and 4, projects that share a name, project references, a nested
project, and assets that fail), and restores with a stand-in `dotnet`, with
projects skipped. Regenerate them with
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-nuget-dependencies --test output`.
`tests/restore.rs` checks what importing and restoring run and read.
