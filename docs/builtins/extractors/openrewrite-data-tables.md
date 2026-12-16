# OpenRewrite data tables

This extractor builds a graph from CSV data tables exported by
[OpenRewrite](https://docs.openrewrite.org/) or Moderne, mapping which external
packages (or types) each Java source file uses in its build module and which
artifacts each build project resolves. Across a pull request, such as a
recipe-driven framework migration, it shows the change structurally: which
packages each file stopped and started using, and which artifacts were removed
or added.

Projections reads the CSV files directly from the revision with its own parser:
no third-party code, JVM, build, downloads, or calls to Moderne. Your
OpenRewrite plugin run or Moderne export produces the tables.

<!-- generated: facts -->

- ID: `openrewrite-data-tables`
- Extraction schema: [`graph/v0`](../../reference/schemas/graph.md)
- Drawn by default with: [`architecture`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has:
  `**/org.openrewrite.java.table.TypeUses.csv`,
  `**/org.openrewrite.java.table.MethodCalls.csv`,
  `**/org.openrewrite.maven.table.DependenciesInUse.csv`

<!-- end generated: facts -->

## When to use it

Use this extractor when reviewing Java changes where types matter: framework and
library migrations (JUnit 4 to 5, `javax` to `jakarta`, switching logging APIs),
API deprecations, and dependency upgrades.

Because OpenRewrite builds its tables from type-attributed source, a statically
imported call like `assertTrue(…)` resolves to the type that declares it. Even
when the call site looks identical in a text diff, the projection distinguishes
`org.junit.Assert` from `org.junit.jupiter.api.Assertions`.

## Produce the tables

Export data tables from three OpenRewrite search recipes:

<!-- prettier-ignore -->
| Recipe | Data table |
|---|---|
| `org.openrewrite.java.search.FindTypes` | `org.openrewrite.java.table.TypeUses` |
| `org.openrewrite.java.search.FindMethods` | `org.openrewrite.java.table.MethodCalls` |
| `org.openrewrite.maven.search.DependencyInsight` or `org.openrewrite.gradle.search.DependencyInsight` | `org.openrewrite.maven.table.DependenciesInUse` |

Group the packages you care about into a declarative recipe, such as
`rewrite.yml` at the project root:

```yaml
---
type: specs.openrewrite.org/v1beta/recipe
name: com.example.ApiUsage
displayName: API usage for Projections
recipeList:
  - org.openrewrite.java.search.FindTypes:
      fullyQualifiedTypeName: org.junit..*
  - org.openrewrite.java.search.FindMethods:
      methodPattern: org.junit..* *(..)
  - org.openrewrite.maven.search.DependencyInsight:
      groupIdPattern: "*junit*"
      artifactIdPattern: "*"
```

Run the recipe with data-table export enabled, using whichever plugin version
your build already configures:

- **Maven:**

  ```sh
  mvn org.openrewrite.maven:rewrite-maven-plugin:<version>:dryRun \
    -Drewrite.activeRecipes=com.example.ApiUsage -Drewrite.exportDatatables=true
  ```

  Tables are written to `target/rewrite/datatables/<timestamp>/`.

- **Gradle:** add `exportDatatables = true` to your `rewrite { }` block and run
  `rewriteDryRun`. Tables are written to
  `<build directory>/reports/rewrite/datatables/<timestamp>/`.
- **Moderne:** export each table as CSV and name each file after its table (see
  below).

`target/` and `build/` are usually ignored, and Projections reads only the files
Git doesn't ignore unless a definition declares them as build output. That
leaves two ways to give it the tables.

### Generate them in CI

Run the recipe in your CI job before the Projections step, and declare the
tables as [build output](../../runner/execution.md#build-outputs):

```json
{
  "id": "test-api-usage",
  "title": "Test API usage",
  "extractor": "openrewrite-data-tables",
  "inputs": {"packages": ["org.junit", "org.mockito"]},
  "renderer": "architecture",
  "execution": {"buildOutputs": ["target/rewrite/datatables/**/*.csv"]}
}
```

For Gradle, declare `build/reports/rewrite/datatables/**/*.csv`. Leave `tables`
unset: the extractor finds the timestamped directory the run wrote. Each run
adds another until the build directory is cleaned, so when there are several
timestamped runs in the same directory the extractor reads the newest; tables in
directories under different parents fail, naming them. Set `tables` to read a
different one. A build with several modules needs one run that covers them all
(see [Multi-module builds](#multi-module-builds)).

Projections reads declared build output wherever it extracts a commit in place:
the commit a CI job checked out and built, or your working tree. Each file and
its digest go in the extraction's provenance. Anywhere else, such as an older
commit read from Git objects, the tables don't exist. There the extraction fails
as unavailable (`BUILD_OUTPUTS_UNAVAILABLE`) instead of drawing an empty graph.

The [GitHub Action](../../setup/ci.md) extracts the commit the job checked out
in place, on pushes and pull requests alike (on a pull request, GitHub's merge
commit), so it reads the tables your recipe step wrote and uploads that commit's
extraction. If the recipe step didn't run, because an `if:` condition skipped
it, say, the run reports the projection as
[not produced](../../setup/ci.md#not-produced), naming the globs, rather than
failing.

To review a change, compare the extractions CI produced for each side instead of
generating the tables yourself. `projections compare --ci` downloads them from
each commit's run, including a pull request run's extraction of its merge
commit, and says when CI hasn't produced one yet (see
[Comparing a pull request](../../setup/ci.md#comparing-a-pull-request)):

```sh
git fetch origin <merge-commit-sha>
projections compare --ci <merge-commit-sha>^1..<merge-commit-sha> -p test-api-usage
```

### Multi-module builds

Run the recipe once, from the directory the build starts in (the Maven reactor's
root or the Gradle root project). That one run parses every module and writes
one directory of tables covering them all, with each source file's path relative
to the Git repository's root, so a definition anywhere in the repository reads
them without setting [`root`](#options).

Don't turn on rewrite-maven-plugin's `runPerSubmodule`. It runs the recipe once
per module, and every run writes its own timestamped directory under the
directory Maven started in, so only the newest would be read and it holds only
the last module's tables. When the extractor finds sibling runs that cover
different build modules (the modules their source files are in, or the build
projects their dependencies are reported for), it fails with that explanation
rather than reading part of the build. Separate runs of the whole build fail the
same way when the newest no longer finds anything in a module an older one did;
clean the build directory, or delete the older runs, and run the recipe again.

### Commit them

Copy the CSV files into a directory Git keeps, like
`.github/projections/openrewrite/`, set `tables` to it, and commit them
alongside the change. Every revision then carries its own tables, so any two
commits compare anywhere, at the cost of regenerating and committing them with
each change.

## What it reads

Each CSV file in the `tables` directories represents one table. The extractor
identifies a file from the `# @name …` comment line above its header, or falls
back to its filename: either the table's class name
(`org.openrewrite.java.table.TypeUses.csv`) or its simple name (`TypeUses.csv`).
Files for other tables are skipped and recorded in `metadata.ignoredFiles`.

Columns match either OpenRewrite's field name (which the plugins write in the
header) or its display name; extra columns are ignored.

<!-- prettier-ignore -->
| Table | Columns read (field name / display name) |
|---|---|
| `TypeUses` | `sourceFile` / `Source file`, `concreteType` / `Concrete type` |
| `MethodCalls` | `sourceFile` / `Source file`, `className` / `Class name`, `methodName` / `Method name` |
| `DependenciesInUse` | `projectName` / `Project name`, `sourceSet` / `Source set`, `groupId` / `Group`, `artifactId` / `Artifact`, `version` / `Version`, `scope` / `Scope` |

Any subset of the three tables works; `metadata.missingTables` lists the absent
ones. A missing column fails extraction with an error naming the file, the
missing column, and the columns present.

From those rows, the extractor builds these entities and relationships:

<!-- prettier-ignore -->
| Item | Kind | Notes |
|---|---|---|
| Build module | `module` | The directory before a source file's `src/`, or `.`, containing the module's sources and build project. |
| Source file | `source` or `test-source` | Uses `test-source` under `src/test/`, `src/testFixtures/`, `src/integrationTest/`, and `src/it/`. |
| Package | `package` | Every package used by a source file. |
| Type | `type` | Emitted only with `detail: "type"`; each package contains its types. |
| Build project | `project` | Named as it appears in `DependenciesInUse`. |
| Artifact | `artifact` | `groupId:artifactId`, carrying `version` (or `versions` when projects resolve different versions). |
| `uses` | relationship | From source to package, with `data.types` for referenced types and `data.members` for called methods (`Assertions.assertTrue`). With `detail: "type"`, from source to type with its called methods. |
| `depends-on` | relationship | From project to artifact, carrying `data.version` and `data.scope`. |

Unresolved types with no package are skipped and listed in
`metadata.unattributedTypes`.

## Options

<!-- generated: inputs -->
<!-- prettier-ignore -->
| Input | Meaning |
|---|---|
| `detail` | Granularity: package (default, packages used per source file) or type (types drawn inside each package). |
| `packages` | Array of package prefixes to include; default every package in the tables. |
| `projects` | Map of build project names (DependenciesInUse's projectName) to module directories when a name differs from its directory. |
| `root` | Project-relative directory the tables' sourceFile paths are relative to; default the repository's root, which OpenRewrite's plugins and Moderne write them relative to. |
| `tables` | Directory (or array of directories and .csv files) with exported data tables; default the one directory with files named after the tables, or the newest of several timestamped runs in the same directory; directories elsewhere fail. |

<!-- end generated: inputs -->

## Extending it with your conventions

The built-in is composable: it is composed from the public
[`openrewrite`](../../../packages/extractors/openrewrite/README.md) library.
Teams run recipes of their own beside OpenRewrite's, such as one that finds the
feature flags each source file checks, and export their data tables to the same
directory. The built-in ignores those tables. Read them after it draws the
source files, and draw what they say about each one, so a review shows what a
change does to your own conventions as well as to its dependencies. You write
this in a small typed program, run as a custom extractor, without forking the
built-in; it keeps every module, source, package and artifact the built-in
draws, under the same IDs. See
[Extending](../../../packages/extractors/openrewrite-data-tables/README.md#extending).

- **`tables`:** reads CSV files directly inside each directory without recursing
  into subdirectories. If you omit `tables`, the extractor looks for the
  directories containing files named after the tables. When there are several,
  it reads the newest only if they are timestamped runs in the same directory
  (`<timestamp>/`, as each recipe run writes them), and fails if they are under
  different directories or the runs cover different build modules (see
  [Multi-module builds](#multi-module-builds)). When a revision doesn't have the
  paths named in `tables` (for example, because it predates them), the
  extraction is empty and lists them as missing inputs.
- **`detail`:** setting `type` draws each package as a boundary around the types
  used from it.
- **`packages`:** prefixes match on package boundaries, so `["org.junit"]` keeps
  `org.junit` and `org.junit.jupiter.api` while excluding `org.junitpioneer`.
- **`projects`:** maps project names to module directories, such as
  `{"Larkspur Core": "larkspur-core"}`. Unmapped projects are placed in the one
  module whose directory matches their name, or in the sole module if there is
  only one. If two modules share that directory name, or nothing matches, the
  project renders outside the modules and appears in
  `metadata.unplacedProjects`.
- **`root`:** tells the extractor which directory the tables' `sourceFile` paths
  are relative to. OpenRewrite's Maven and Gradle plugins, and Moderne's
  exports, write them relative to the Git repository's root wherever the build
  started, which is the default, so a definition in a subdirectory needs no
  `root`. The value is relative to the project; set it only for tables whose
  paths start elsewhere, such as `"root": "."` for paths relative to the
  project.

## What a comparison shows

The extractor's test fixture and the graph renderer's
`openrewrite-junit5-migration` scenario show a synthetic example: an invented
project, Larkspur, migrating tests from JUnit 4 to JUnit 5 as OpenRewrite's
JUnit 5 recipes do.

Before the change, the tests use `org.junit` (`Assert`, `Before`, `Rule`,
`Test`), `org.junit.rules` (`TemporaryFolder` and its `Builder`), and
`org.junit.runners` (`Parameterized`), while the build project depends on
`junit:junit` 4.13.2. Afterward, those `uses` edges disappear and new ones point
to `org.junit.jupiter.api` (including statically imported `Assertions` calls),
`org.junit.jupiter.api.io` (`TempDir`), and `org.junit.jupiter.params`.
`junit:junit` is replaced by the JUnit Jupiter and Platform artifacts,
`mockito-core` changes version, and existing Mockito and Hamcrest usage stays
untouched.

You can see immediately that nothing still references `org.junit`, without
having to search through the text diff.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "openrewrite-data-tables",
  "id": "openrewrite-data-tables",
  "renderer": "architecture",
  "title": "OpenRewrite data tables"
}
```

<!-- end generated: definition -->

To point at a specific directory and filter to particular packages:

```json
{
  "id": "test-api-usage",
  "title": "Test API usage",
  "extractor": "openrewrite-data-tables",
  "inputs": {"tables": ".github/projections/openrewrite", "packages": ["org.junit", "org.mockito"]},
  "renderer": "architecture"
}
```

## Limitations

- **Tables must match the revision.** Because Projections never runs
  OpenRewrite, stale CSV files reflect an older snapshot of the code. Generate
  them in CI before the Projections step, or regenerate and commit them with
  each change (see [Produce the tables](#produce-the-tables)).
- **Coverage depends on your recipe.** Only packages matching your recipe's type
  patterns appear in the tables, so target the packages relevant to the change
  rather than `*..*`.
- **Type attribution comes from OpenRewrite.** Running without compiled classes
  on the classpath leaves more calls unattributed; the plugins' `dryRun` and
  `run` goals compile the project first.
- **Single repository only.** Filter a multi-repository Moderne export down to
  one repository's rows before reading it here.

## Related

- [`architecture` presentation](../renderers/graph.md#architecture): renders
  modules (and packages in `type` detail) as boundaries.
- [`spring-di`](spring-di.md): another JVM extractor that runs the application
  instead of reading exported tables.
