---
description: "Built-in graph renderer: graphs, DAGs and architectures"
---

# Graph renderer

`@githubnext/projections-renderer-graph` is the built-in renderer for `graph`,
`graph-horizontal`, `dag`, `architecture`, `infrastructure` and `dependencies`
definitions. It reads `init.projection.renderer` to choose the presentation, so
one bundle (and one copy of the graph layout engine) serves all six names. The
DAG and architecture renderers were separate packages
(`@githubnext/projections-renderer-dag` and `-architecture`); they are now
presentations of this bundle, and their scenarios live in `scenarios.json` here.

- `graph-horizontal` is the same graph laid out left to right.
- `dag` presents pipelines, build and dependency graphs. A single extraction
  whose entities are all `job`s routes each complete shared-prerequisite stage
  (`precedes` relationships) through one join/split point that ELK places as a
  node of its own, with a menu to inspect each dependency.
- `dependencies` is a package dependency graph, left to right from the workspace
  members (`data.workspaceMember`, as `workspace-dependencies` and
  `cargo-dependencies` write them), NuGet projects and target frameworks, Python
  projects (`python-dependencies`), or the `project` entities of
  `bundler-dependencies`, `go-dependencies`, `mix-dependencies` and
  `composer-dependencies` (whose `replaces` relationships link a split
  monorepo's root to the packages it replaces): what each one pulls in, directly
  and transitively. It replaces the former list renderer
  (`@githubnext/projections-renderer-dependencies`), which only repeated the
  flat package list GitHub's dependency review already shows. See
  [Dependency graphs](#dependency-graphs).
- `graph`, `graph-horizontal`, `dag` and `architecture` set a card's label in
  sans when it reads as words ("Refresh upcoming and missing episodes") and in
  monospace otherwise (`TmdbRefreshUpcomingEpisodes`), by the rule the
  `code-font` check holds text to (the SDK's `readsAsProse`).
- `graph`, `graph-horizontal`, `dag` and `architecture` show facts from `data`
  when asked, through controls a definition presets in
  `presentation.rendererOptions`: **Subtitle** (`subtitle`, a `/data/<field>`
  pointer to text) draws a field under each card's label in sans, **Icon**
  (`icon`, always offered with the `icon` field, and any other field naming one
  of the kit's `cardIconNames`: the SDK's subjects such as `package` or `job`,
  or Lucide names such as `terminal`) draws that icon before each card's kind
  line and a boundary's heading (any other name draws none, and the summary bar
  warns of it as an `unknown-icons` fact), **Size by** (`sizeBy`, a numeric
  field) shows a compact number on the right of the kind line. A definition can
  replace **Size by** with `metrics`, an ordered array of numeric field pointers
  with units and optional icons, for example
  `[{"field":"/data/tests","unit":"tests","icon":"flask-conical"}]`. **Badges**
  (`badges`) draws a field's values as monospace pills under each card's label,
  **Labels** (`labels`) as sans ones, **Highlights** (`highlights`) first in the
  accent color with a shield and **Tags** (`tags`) last as a quiet line of code,
  **Color by** (`colorBy`: `kind` or a field) draws a band in a color per value
  along each card's leading edge (a field of language names in their GitHub
  colors), **Relationships** (`relationships`: `all` or one kind) draws one kind
  of relationship, and **Relationship colors** (`relationshipColors`, offered
  when two or more relationship kinds are drawn, on by default only when two
  cards are linked by relationships of different kinds that no declared
  vocabulary labels) colors each relationship kind. The host legend lists the
  colors and the **Size by** field. Only fields the document has are offered
  (`src/facts.ts`); the kit's `GraphCanvas` draws them (`subtitle`, `icon`,
  `detail`, `metrics`, `badges`, `accent`).
- `architecture` uses compound mode: an unambiguous, containment-only `module`
  becomes a dashed boundary around its children instead of `contains` arrows.
  Boundaries are ELK compound nodes, laid out with their children, and
  interpolate with them. Each card names its kind, and the host's summary bar
  counts the components of each kind (`contains` relationships are drawn as
  boundaries, not counted, and so are modules when every one is a boundary, see
  the kit's `boundaryNouns`), so there is no kind legend. One revision of up to
  60 components draws every one. In a comparison of more than 40 components (or
  one revision of more than 60), each unchanged boundary collapses into a
  summary card that counts its components and carries the boundary's own `data`,
  with its relationships joined to the card; activating it (a click, a double
  click, Enter or Space) expands it, and the kit draws an expand or collapse
  icon on such cards (`syntheticAction`'s `expanded`)
  (`src/architecture/collapse.ts`). The boundary kinds it knows draw their
  subject icon before their heading or kind line, and so does a summary card
  standing for one: `module`, `package`, and `host` for an Aspire `app-host`. In
  an Aspire app model (a document with an `app-host`), so do the resource kinds
  `aspire-app-model` writes: `host` for a project or external service,
  `application` for an executable, `workload` for a container, `schema` for a
  database, database server, cache or storage, `event` for a broker, queue,
  topic or subscription, `setting` for a parameter or connection string and
  `credential` for a secret parameter (an environment or other resource draws
  none). An icon the **Icon** control names from the card's data comes first. A
  conditional resource's `data.condition` is its subtitle, `when <condition>`
  (`kindSubtitle`), where the **Subtitle** control's field gives none; in the
  diff, a modified card whose condition changed lists `condition old → new`
  first among its changes instead (`src/architecture/conditions.ts`).
- `infrastructure` presents
  [the infrastructure model](../../../docs/models/infrastructure-model.md)
  (`terraform-infrastructure`, `terraform-modules`, `kubernetes-resources`,
  `azure-what-if`) as a resource graph. A card's kind line is its resource type,
  as code (`aws_db_instance`, `virtualNetworks/subnets`), and its label the
  resource name. Modules, resource groups and containment-only parent resources
  (a virtual network around its subnets) are boundaries. The kinds of the model
  that say what something is draw their subject icon: `module`, `namespace` for
  a resource group and `setting` for a module's input variable (resources, whose
  kind line is their type, data sources, outputs and local values none). A
  change is worded as its planned action, as a badge and a word in the status
  footer: Create, Destroy, Replace (`Replace, create first` when created before
  destroyed), Update in place, Redeploy, Read, Import, Forget and Moved, so a
  replacement never reads like an update and a destruction never rests on red
  alone. An extraction of what configuration declares rather than a plan
  (`metadata.planned: false`, as `terraform-modules` writes) has no planned
  actions: its changes keep the plain words (Added, Removed, Modified) and the
  summary bar counts kinds (resources, variables, outputs, local values) instead
  of stating a plan. One revision shows each pending action after its type
  (`aws_db_instance · Replace`). The host's summary bar states the plan, each
  action with its count, filtering to its resources (below). With the
  **Dependents** control (on by default), selecting a resource brings forward
  everything with a path of `references` to it and recedes the rest; the caption
  says how many resources depend on it.

Graphs are laid out densely with ELK's layered algorithm, in level layers (each
layer's cards share one top, or one left edge), with each card over the card it
links to wherever it can sit there, so that relationship runs straight, and
relationships that leave and enter the cards' faces along the layers (top to
bottom, or left to right for `graph-horizontal`), several into one card at
evenly spaced ports across its face. Six or more cards that share every
relationship (such as a toolset's tools that all require one scope) wrap into a
block instead of one wide row: a captioned tray of cards in lines that ELK
places as a single node, with one route from each source and one to each target
(the kit's `GraphLayout.blocks`). A graph's cards share the width its longest
card text needs, from 112 to 216 units (a longer label wraps between its words
onto up to three lines, the card growing to hold them, and only a label longer
still is cut, keeping its end, with the card's tooltip holding it whole), and
one revision's cards leave out the status footer a comparison reserves, so
typical graphs open fitted with their text at full size. Comparisons animate in
the comparison's own step order with the [renderer kit](../kit/README.md)'s
staged graph canvas: Before and After keep the layers and order of the union of
both revisions, the first step makes room for every arrival, the steps between
hold still while entities fade in and out where they belong, and the last step
closes the gaps. Every step keeps the union's boundaries, so a module emptied by
removals stays a boundary, and when a revision's own layout would move a card or
boundary through another, that end keeps the union's places instead. Removals
fade before their gap closes, additions get room before they fade in,
relationships fade with the endpoint that brings or takes them and crossfade
when rewired between survivors, and routes morph with their cards. Framing
covers every layout and never changes while scrubbing. Change emphasis follows
the host's `highlighting` and is absent at both endpoints. Step boundaries are
reported with `client.steps`.

Every presentation also has a **Diff** mode: one static union of both revisions,
laid out once (the union layout the animation passes through, so it stays close
to Before and After), with every change marked where it is: added cards and
relationships in the added hue, removed ones kept in place, dashed and struck
through, modified cards that hold coloured changes neutral (change colours never
nest) with a renamed label or a changed version shown old (struck through) then
new and their status in its change's hue (a card whose only change is a summary
note, such as a bulky object's, keeps its amber fill and edge), a modified
card's changed `data` fields listed on it (each old value struck through, then
the new; `infrastructure` lists its attribute changes instead, below), and a
relationship rewired between other endpoints drawn twice, its old route dashed
and removed, its new one added. The host's summary bar along the bottom of every
view counts each kind and its changes, in the renderer's nouns (the dependency
graph says workspaces, packages and dependencies; containment drawn as
boundaries is no figure), then states as facts what those counts can't; no
presentation draws a summary line over the graph:

- `graph`, `dag` and `architecture`: the bar's counts are their summary (and
  architecture's component kinds, which no legend lists); a DAG's `precedes`
  relationships count as dependencies (`6 dependencies`), not as a verb. A
  merged before/after graph suits DAGs and architecture because their layout is
  their meaning: survivors stay in their layers and order.
- `infrastructure`: the plan, each planned action with how many resources it
  touches and its icon, in Terraform's order
  (`2 to add · 3 to change · 1 to replace · 1 to destroy · 1 to move`; modules
  and resource groups are boundaries and aren't counted), each filtering to its
  resources. In one revision the plan counts each resource's own pending action
  (`data.action`), as a plan's summary line does. A changed resource's card
  lists its attribute changes (`data.values`, down to the setting that changed:
  `properties.hardwareProfile.vmSize`), each path with the old value struck
  through and the new one, what forces a replacement (`data.replacePaths`) first
  and values known only after apply last; the card shows three, then counts the
  rest.

Diff cards show their data whole: long types, names, versions and values wrap
(after `_ . / - , :` first) and the card grows, never ending in an ellipsis. The
diff opens fitted, every card in view, as every mode and a single revision do,
unless that draws text below the kit's 8 px opening floor: then it opens at the
floor on the top row's leftmost card and scrolls.

- `dependencies`: the bar counts workspace members, packages and dependencies
  with their changes, then upgrades and downgrades by the part of the version
  that moved, in the cards' words
  (`18 major upgrades · 6 minor upgrades · 4 patch upgrades`, from the versions
  themselves), packages whose versions can't be ordered or that were renamed,
  and how many changed packages are direct dependencies, each filtering to its
  packages. A changed version reads old struck through, then new, and the footer
  names the bump (`Major upgrade`, `Patch downgrade`).

Build with `npm run build -w @githubnext/projections-renderer-graph`.

## Dependency graphs

Lockfiles resolve hundreds of packages, so the `dependencies` presentation shows
the structure that explains a change and summarizes the rest:

- **Always shown:** the roots, every package they depend on directly, every
  changed package, both ends of every changed relationship, and the shortest
  path from a root that pulls each of them in (breadth-first in ID order, so the
  same documents always present the same graph). The exception is transitive
  churn (`churn.ts`): a changed package that, in each revision it's in, is
  reachable only through changed direct dependencies, or that only moved to
  another version (a version bump, or npm installing it under another key while
  a package of its name is in the other revision). It is summarized like an
  unchanged package, counted per revision on the card of the shown package that
  pulls it in there, and that card presents it (`data-entity-aliases`). A
  migration such as webpack to Rspack, even across a pull request that also
  refreshes the lockfile, reads as its direct changes. A summary card whose
  count differs between revisions is marked modified, and steps referencing
  folded packages map to their owners' summary cards.
- **Summarized:** every other package belongs to the first shown package that
  pulls it in, nearest the roots first, and that package gets one summary card.
  A summary that counts no change is a compact card, one line with the package
  icon, "12 transitive packages" and an expander, like the Changes scope's
  neighbour groups (`isCompactSummary`, the kit's `GraphCanvasProps.compact`); a
  changed one (added, removed, or counting a change) keeps its full card, with
  its "Transitive" kind line, "12 more packages" and its status band. Selecting
  a summary expands its owner by one level, and the card stays in its place on
  screen (the same ID and, compact, the same words and size, so it keeps focus
  and stays put while the packages it counts fade in around it; a full card
  reads "Collapse 12 packages"), which closes the group again and clears a
  selection it hides. Packages expanded inside a collapsed group open again with
  it. The host-drawn **All packages** toggle shows everything (up to the
  canvas's entity limit) and no collapse cards. Summaries are presentation only:
  they carry `data-graph-synthetic`, never a selection ID, and arrive and leave
  in the step of the package that owns them, so they look changed at either
  endpoint only when folded churn changes their count.
- **Edges:** a shared package (`debug`, required by five others) would pull an
  edge from each of its dependents across the graph, so in All each shown
  package keeps the edge from the package that first pulls it in (its primary
  path, breadth-first from the roots in ID order) and every dependency added or
  removed. Only unchanged edges and version-range updates are left out, and the
  package's own card shows its new version, so no change is hidden. The
  host-drawn **Every dependency** toggle draws them all again. The Changes scope
  draws every edge between two cards it draws: it already chose which packages
  to draw. A package's kind line counts its dependents that aren't visibly
  connected to it ("Package · +3 dependents"): those not drawn as cards (folded
  into a summary card, or left out of the Changes scope) and, in All, those
  drawn as cards whose edges primary paths leave out. A dependent whose edge is
  drawn is never counted.
- **Focus:** selecting a package brings forward everything that depends on it
  and everything it depends on, drawn edge or not, and recedes the rest; the
  footer says how many ("3 packages depend on debug; it depends on 1 package").
- **Changes scope:** the host's Changes scope lays out the changes with the path
  that pulls each one in: a changed package with its primary path (the packages
  that first pull it in, nearest the workspace, up to a root), which ends at the
  card or the fold that counts it, and a changed dependency with what depends on
  the package that declares it. A changed package's other dependents stay out:
  the fold that counts it says how many direct dependencies left out also reach
  it ("Transitive · stringio: +15 dependents", the count alone for a long name
  or several packages), so a bot's bump of a package that many direct
  dependencies share draws a few cards. The package a changed dependency points
  at is drawn as its end, without its other dependents, so a one-edge change in
  a large monorepo stays small. A path ending at a NuGet target framework keeps
  its project, whose card it is drawn on; a package no root reaches has no path
  and keeps everything that depends on it. All, or opening a fold, still shows
  everything.
- **Cards** name the kind (`workspace`, `package`, or the extractor's own such
  as `project`) and show the package name and version as identifiers in the
  theme's monospace font; a version change crossfades with the card's step. A
  long name wraps after its dots onto up to three lines (the kit's
  `GraphCanvasProps.labelLines`), so NuGet's dotted IDs show whole on cards no
  wider than their widest line needs. While emphasized, a version change names
  the part that moved (Major upgrade, Patch downgrade), as Diff mode's footer
  does, beside the `upgraded` or `downgraded` icon, in the card's reserved
  status footer (Modified when the versions can't be ordered), and its
  accessible name says so; the summary label is sans.
- **Sources:** a package whose source changed (`src/dependencies/sources.ts`,
  reading workspace-dependencies' `data.source`, `data.sources` (every installed
  copy's, where they differ) and `data.integrity`) says so before anything else:
  fetched from another host (`Source changed` and the line
  `Source changed registry.npmjs.org → npm.example.net`), another kind of source
  (`registry.npmjs.org → Git · ssh://github.com`), or the same version from the
  same source with another integrity hash (`Contents changed`,
  `Same version, different contents` and the two fingerprints, shortened as a
  commit is: `integrity sha512 9956e573 → sha512 05f72bb3`). A host no package
  of the base revision came from is `New source host`, with the line
  `Host new to this workspace`. The status part has the warning icon and comes
  before a version change's (`New source host · Patch upgrade`); the
  extraction's raw `source` and `integrity` values are never listed as fields.
  An integrity hash gained or lost at the same version (both revisions recording
  sources) is a line with the one fingerprint, `integrity sha512 9956e573`, not
  a contents change, and keeps its package out of churn. Such a package is never
  transitive churn, so it is always drawn, and the summary bar counts these
  first: `packages from a new host`, `sources changed` and
  `packages with new contents at the same version`. An extraction without
  sources (one from before they were recorded, or another extractor's, such as
  Cargo's `source` text, which is listed as a field like any other) shows none.
- **Declared ranges:** a package with no resolved version in either revision (no
  lockfile, or one that doesn't record it) shows the ranges its dependents
  declare (`^1.2`, or `^1.2, ~1.4` when they differ) where a version would be,
  from the whole comparison, so every scope shows the same ranges. When a
  declaration changes its range, or one is added or removed, the package is
  modified with it: its card reads `^1.2 → ^1.3`, it is counted with the
  upgrades and downgrades (or as changed otherwise), and it changes in the first
  step that changes one of its declarations (`src/dependencies/ranges.ts`).
- **Aliases:** a package a dependency installs under another name (an npm alias,
  `"web-vitals-soft-navs": "npm:web-vitals@6.2.1"`, or a pnpm or Bun workspace
  alias), whose dependency records that name as `data.alias`, says it under its
  name: `imported as web-vitals-soft-navs`, or `also imported as …` when another
  dependent imports it under its own name. So a package installed both as itself
  and under an alias doesn't read as one package installed twice. The names are
  its dependents', from the whole comparison like declared ranges, so a package
  isn't modified when only they change: its subtitle changes in the step of the
  dependency that changes them (`src/dependencies/import-names.ts`).
- NuGet's `resolved` relationships (target membership of every package) are not
  dependencies and aren't drawn; `direct-dependency` and `depends-on` are.
- **Indirect requirements:** a relationship from a root with `data.indirect`
  (Go's `// indirect` requirements, which `go.mod` doesn't say what needs, or a
  locked package nothing declared reaches) is drawn, but its package isn't a
  direct dependency: it folds into the root's summary card like any transitive
  package, an upgrade of it is churn the summary card carries, one added or
  removed shows on its own, and it isn't counted among the changed direct
  dependencies (`isIndirect` in `src/dependencies/kinds.ts`).
- **Target frameworks:** when every NuGet project targets exactly one, the same
  row in both revisions, and neither changes by itself
  (`src/dependencies/fold.ts`), a project and its framework are one card: the
  framework's, whose dependencies it draws and which selecting it (or the
  project) selects, shown with the project's kind and name and the framework at
  the right of its kind line. The column of framework cards (each repeating its
  project) goes, so a .NET library fits a narrow stage. A project with several
  frameworks, a retargeted one or a framework without a project keeps every
  project and framework a card, in every project, so the packages each project
  pulls in stay in one column.

Fixtures: `fixtures/npm-workspace-v{1,2,3}.json` are real extractions of the npm
workspace revisions in `fixtures/npm-workspace/`, regenerated with
`node packages/renderers/graph/fixtures/make-dependencies.mjs`;
`fixtures/npm-sources-{before,after}.json` are real extractions of a synthetic
npm workspace whose packages move to another registry, to Git and to other
contents, regenerated with
`node packages/renderers/graph/fixtures/make-sources.mjs`;
`fixtures/nuget-*.json` are synthetic NuGet-shaped extractions written by
`fixtures/make-nuget.mjs`; `fixtures/python-workspace-{2025,2026}.json` are real
extractions of the uv workspace revisions in `fixtures/python-workspace/`,
regenerated with `node packages/renderers/graph/fixtures/make-python.mjs`.
