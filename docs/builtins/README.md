# Built-in extractors, renderers and comparator

Every projection has three parts: an **extractor** reads the repository, a
**comparator** decides what changed between two revisions, and a **renderer**
draws the result. Projections ships built-ins for all three, and you can swap
any of them out for your own.

Each page below covers one built-in—what it shows, what it reads, its options,
what a comparison reports, and when it makes sense to build your own instead.
The VS Code extension also opens these pages when you select a built-in part.

## Extractors

<!-- generated: extractors -->
<!-- prettier-ignore -->
| Extractor | What it reads | Schema | Drawn with |
|---|---|---|---|
| [`workspace-dependencies`](extractors/workspace-dependencies.md) | Node workspace packages, declared dependency ranges and lockfile resolutions for npm, pnpm, Yarn and Bun. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`repository-map`](extractors/repository-map.md) | Tracked and untracked nonignored file hierarchy. | `graph/v0` | [`file-packing`](renderers/file-packing.md) |
| [`typescript-public-api`](extractors/typescript-public-api.md) | TypeScript compiler public export model. | `api/v0` | [`api`](renderers/api.md) |
| [`rust-public-api`](extractors/rust-public-api.md) | rustdoc JSON public items. | `api/v0` | [`api`](renderers/api.md) |
| [`go-public-api`](extractors/go-public-api.md) | go/types exported declarations, method sets and fields. | `api/v0` | [`api`](renderers/api.md) |
| [`go-request-flows`](extractors/go-request-flows.md) | The HTTP routes a Go module registers (net/http, chi, gorilla/mux, gin, echo, fiber), the module functions they call and the databases, caches, queues, outside services and feature flags those read, write, call or check. | `architecture/v0` | [`architecture`](renderers/graph.md) |
| [`swift-public-api`](extractors/swift-public-api.md) | Swift compiler symbol graph public declarations. | `api/v0` | [`api`](renderers/api.md) |
| [`python-public-api`](extractors/python-public-api.md) | A Python package's public modules, functions, classes and constants, parsed without importing it. | `api/v0` | [`api`](renderers/api.md) |
| [`php-public-api`](extractors/php-public-api.md) | A Composer package's public namespaces, classes, interfaces, traits, enums, functions and constants, parsed without running PHP. | `api/v0` | [`api`](renderers/api.md) |
| [`cargo-dependencies`](extractors/cargo-dependencies.md) | Resolved Cargo metadata. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`swift-package-dependencies`](extractors/swift-package-dependencies.md) | Swift package products, targets, target dependencies and package dependencies with Package.resolved versions. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`xcode-modules`](extractors/xcode-modules.md) | Xcode targets with their module names, target and package product dependencies, and the modules their Swift sources import. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`nuget-dependencies`](extractors/nuget-dependencies.md) | Resolved NuGet project.assets.json graph. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`python-dependencies`](extractors/python-dependencies.md) | Python projects and the packages uv.lock, poetry.lock, pdm.lock or pinned requirements files resolve for them. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`bundler-dependencies`](extractors/bundler-dependencies.md) | The gems a Gemfile.lock locks, what each depends on and which the Gemfile declares; for a gem that tracks no lockfile, what its gemspec declares. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`go-dependencies`](extractors/go-dependencies.md) | The modules a go.mod requires, direct or indirect, with their versions, replacements and exclusions. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`mix-dependencies`](extractors/mix-dependencies.md) | The Hex and Git packages a mix.lock locks, what each depends on and which each mix.exs declares. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`composer-dependencies`](extractors/composer-dependencies.md) | The packages each composer.json requires and its composer.lock locks, with a monorepo's own packages linked through path repositories and replace. | `graph/v0` | [`dependencies`](renderers/graph.md) |
| [`terraform-infrastructure`](extractors/terraform-infrastructure.md) | Terraform resources, modules and references, with each resource's planned action. | `architecture/v0` | [`infrastructure`](renderers/graph.md) |
| [`terraform-modules`](extractors/terraform-modules.md) | Resources, data sources, module calls, variables, outputs and locals that a repository's Terraform modules declare, and the references between them, read from .tf files without a plan. | `architecture/v0` | [`infrastructure`](renderers/graph.md) |
| [`azure-what-if`](extractors/azure-what-if.md) | Azure resources, containment and references, with each resource's what-if change. | `architecture/v0` | [`infrastructure`](renderers/graph.md) |
| [`kubernetes-resources`](extractors/kubernetes-resources.md) | The objects a repository's Kubernetes manifests declare, by namespace, and the references between them (Ingresses, Services, workloads, configuration, autoscalers and role bindings), read from plain manifests, rendered ones or a Helm chart. | `architecture/v0` | [`infrastructure`](renderers/graph.md) |
| [`aspire-app-model`](extractors/aspire-app-model.md) | The resources an Aspire AppHost declares (projects, containers, executables, databases, caches, brokers and parameters) with their references and waits, read from its C# source. | `architecture/v0` | [`architecture`](renderers/graph.md) |
| [`github-actions-jobs`](extractors/github-actions-jobs.md) | Triggers, jobs, needs and matrices declared by a GitHub Actions workflow. | `dag/v0` | [`github-actions`](renderers/github-actions.md) |
| [`github-agentic-workflows`](extractors/github-agentic-workflows.md) | GitHub Agentic Workflows: what starts each one, its engine, tools and their scope, network, permissions, safe outputs, budgets and imports, and whether its lock file is current. | `architecture/v0` | [`agentic-workflows`](renderers/agentic-workflows.md) |
| [`tetragon-policies`](extractors/tetragon-policies.md) | Kernel and user-space hooks that Tetragon tracing policies observe or enforce, with their conditions and the workloads they apply to. | `architecture/v0` | [`runtime-policy`](renderers/runtime-policy.md) |
| [`dotnet-public-api`](extractors/dotnet-public-api.md) | Roslyn/.NET effective public API. | `api/v0` | [`api`](renderers/api.md) |
| [`dotnet-di`](extractors/dotnet-di.md) | Executed .NET service registrations and the constructor graph they compose. | `architecture/v0` | [`dependency-injection`](renderers/dependency-injection.md) |
| [`effect-di`](extractors/effect-di.md) | Effect services, Layer registrations and their typed dependencies. | `architecture/v0` | [`dependency-injection`](renderers/dependency-injection.md) |
| [`nestjs-di`](extractors/nestjs-di.md) | NestJS modules, providers and the dependency graph the application's own container resolves. | `architecture/v0` | [`dependency-injection`](renderers/dependency-injection.md) |
| [`spring-di`](extractors/spring-di.md) | Spring Boot beans and the dependencies the application's own bean factory resolves. | `architecture/v0` | [`dependency-injection`](renderers/dependency-injection.md) |
| [`openrewrite-data-tables`](extractors/openrewrite-data-tables.md) | External packages used by each Java source file and each build project's dependencies, read from exported OpenRewrite or Moderne data tables. | `graph/v0` | [`architecture`](renderers/graph.md) |
| [`efcore-schema`](extractors/efcore-schema.md) | Effective EF Core model. | `database/v0` | [`database`](renderers/database.md) |
| [`django-migrations`](extractors/django-migrations.md) | The schema a Django project's or library's committed migrations build: tables, columns, keys, indexes and constraints. | `database/v0` | [`database`](renderers/database.md) |
| [`django-schema`](extractors/django-schema.md) | Initialized Django application model registry. | `database/v0` | [`database`](renderers/database.md) |
| [`code-statistics`](extractors/code-statistics.md) | Counted files, code, comment and blank lines by language, split into test and other files. | `metrics/v0` | [`code-statistics`](renderers/code-statistics.md) |
| [`prisma-schema`](extractors/prisma-schema.md) | Prisma data model: tables, columns, keys, indexes, relations and enums. | `database/v0` | [`database`](renderers/database.md) |
| [`drizzle-schema`](extractors/drizzle-schema.md) | Database schema from Drizzle ORM migration snapshots for PostgreSQL, MySQL and SQLite. | `database/v0` | [`database`](renderers/database.md) |
| [`jpa-schema`](extractors/jpa-schema.md) | JPA and Hibernate entities in Java and Kotlin sources: tables, columns, keys, indexes, foreign keys and join tables. | `database/v0` | [`database`](renderers/database.md) |
| [`rails-schema`](extractors/rails-schema.md) | Rails db/schema.rb or db/structure.sql: tables, columns, keys, indexes, foreign keys and enums. | `database/v0` | [`database`](renderers/database.md) |
| [`rails-routes`](extractors/rails-routes.md) | Rails config/routes.rb: each route's verb, path, controller action and name. | `api/v0` | [`api`](renderers/api.md) |
| [`ecto-schema`](extractors/ecto-schema.md) | Ecto schema modules: tables, fields, keys, associations and embeds, with the indexes and check constraints migrations add. | `database/v0` | [`database`](renderers/database.md) |
| [`phoenix-routes`](extractors/phoenix-routes.md) | A Phoenix router: each route's verb, path, controller or LiveView action and pipelines. | `api/v0` | [`api`](renderers/api.md) |
| [`laravel-schema`](extractors/laravel-schema.md) | The tables a Laravel application's migrations build: columns, keys, indexes and foreign keys. | `database/v0` | [`database`](renderers/database.md) |
| [`laravel-routes`](extractors/laravel-routes.md) | A Laravel application's routes: each route's verbs, path, controller action, name and middleware. | `api/v0` | [`api`](renderers/api.md) |
| [`nestjs-routes`](extractors/nestjs-routes.md) | A NestJS application's controllers: each route's method, path, controller handler, version and guards. | `api/v0` | [`api`](renderers/api.md) |
| [`go-orm-schema`](extractors/go-orm-schema.md) | Tables, columns, keys and indexes of the xorm and GORM models a Go application registers, read from their struct tags. | `database/v0` | [`database`](renderers/database.md) |
| [`sql-schema`](extractors/sql-schema.md) | The tables a schema written in SQL declares, or its migrations build: columns, keys, indexes, checks, foreign keys, views and enums. | `database/v0` | [`database`](renderers/database.md) |
| [`openapi-spec`](extractors/openapi-spec.md) | The operations, schemas, shared parameters and responses, and security schemes an OpenAPI 3.x or Swagger 2.0 document declares, read from the committed JSON or YAML. | `api/v0` | [`api`](renderers/api.md) |
| [`graphql-schema`](extractors/graphql-schema.md) | The types, fields, arguments, enum values and directives a GraphQL schema declares, read from its committed SDL files, extensions folded in. | `api/v0` | [`api`](renderers/api.md) |
| [`renderer-scenarios`](extractors/renderer-scenarios.md) | Renderer fixture scenarios (projections.scenarios documents) with their synthetic extractions and comparisons. | `graph/v0` | [`gallery`](renderers/gallery.md) |
| [`scip-file-references`](extractors/scip-file-references.md) | Cross-file definition references from a SCIP index produced by the project's own indexer. | `graph/v0` | [`graph`](renderers/graph.md) |
| [`command-output`](extractors/command-output.md) | Captured stdout from named CLI commands. | `graph/v0` | [`text-diff`](renderers/text-diff.md) |
| [`mcp-server`](extractors/mcp-server.md) | The tools, resources, resource templates and prompts a Model Context Protocol server lists, with each definition's estimated tokens, read by starting the server over stdio as the repository configures it. | `api/v0` | [`api`](renderers/api.md) |

<!-- end generated: extractors -->

## Comparator

The [default comparator](comparators/default.md) matches items by ID and
declared renames, assigns each change's status, and orders the resulting steps.
When you need domain-specific rules, a comparator file layers them on top of it.

## Renderers

<!-- generated: renderers -->
<!-- prettier-ignore -->
| Renderer | What it draws | Also answers to |
|---|---|---|
| [Agentic workflows](renderers/agentic-workflows.md) | each workflow's triggers, scope, outputs and budgets, and the direction each change moves them. | — |
| [API](renderers/api.md) | exported declarations with before and after signatures. | — |
| [Code statistics](renderers/code-statistics.md) | per-language counts as bars or share, staged by the comparison's steps. | — |
| [Database](renderers/database.md) | relationship-aware ERD cards with staged schema transitions. | `schema` |
| [Dependency injection](renderers/dependency-injection.md) | composed registrations with their lifetime marks, staged by the comparison's steps. | — |
| [File packing](renderers/file-packing.md) | files as circles sized by their bytes, packed inside their folders. | `treemap` |
| [Gallery](renderers/gallery.md) | renderer scenarios, each drawn by its own built-in renderer, nested. | — |
| [GitHub Actions](renderers/github-actions.md) | a workflow's triggers, its jobs and their needs, each job's runner, timeout and actions, and its matrix as a grid of runs. | — |
| [Graph](renderers/graph.md) | staged, identity-stable graph transitions (graph, graph-horizontal, dag, architecture, infrastructure and dependencies). | `graph-horizontal`, `dag`, `architecture`, `infrastructure`, `dependencies` |
| [Runtime security policies](renderers/runtime-policy.md) | hooks, the rules that act there, their effect and who they apply to. | — |
| [Text diff](renderers/text-diff.md) | captured text outputs compared line by line. | — |

<!-- end generated: renderers -->

## Writing a page

Each built-in gets one page named after its ID: `extractors/<id>.md`,
`renderers/<name>.md`, or `comparators/default.md`. Running `npm run docs:check`
fails if any built-in is missing a page or if a page doesn't match a built-in.
Write these pages for people using the built-in rather than people maintaining
it. Implementation details like ABIs, build steps, and test suites belong in the
package README, which you can link from **How it works**.

Anything between `<!-- generated: NAME -->` and `<!-- end generated: NAME -->`
is generated from the CLI's extractor catalog, the renderer manifests, and the
schemas. Run `npm run docs:generate` to refresh those blocks, and write
everything else by hand. Follow this section order, skipping any section that
doesn't apply:

1. The built-in's title and a short opening paragraph explaining what it shows
   and what question it answers.
2. The generated `facts` block.
3. **When to use it** — which repositories and changes it fits, and what falls
   outside its scope.
4. **What it reads** (for extractors), **What it draws** (for renderers), or
   **How it decides** (for the comparator).
5. **Options** — an extractor's generated `inputs`, a renderer's controls and
   their `presentation.rendererOptions` IDs, or the comparator's generated
   `options`.
6. **What a comparison shows** — change kinds, interpretations, and summary-bar
   facts.
7. **Start from this definition** — the generated `definition` block.
8. A screenshot, if one exists.
9. **Limitations**.
10. **Related** — links to other relevant built-ins.
11. **How it works** — a single line linking to the package README.
12. **Build your own** — reasons specific to this part, starting with lighter
    alternatives, followed by how to get started in VS Code and the CLI and what
    the development loop looks like.

Use sentence case for prose, keep data verbatim, and wrap identifiers, paths,
IDs, and commands in code spans.

To propose a new built-in extractor, see
[contribute a built-in extractor](../guides/contribute-a-built-in-extractor.md).
