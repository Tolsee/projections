// The local runner's HTTP API responses that its clients (the Inspector, editors) decode: the CLI's
// `projections view` / `serve --stdio` service. Internal and unversioned: the runner and its clients ship from
// the same commit, so these are not published with the versioned schemas. `internal/runner-api.json` is
// generated from them, and the CLI's service tests check every response the Rust service writes against it.
import Type, {type Static, type TProperties, type TSchema} from 'typebox'
import type {ComparisonDocument, Definition, Diagnostic, ExtractionDocument, Verification} from '../index.js'
import {InvalidDefinitionSchema} from '../typebox/cli-common.js'
import {Dictionary, MaxTimeoutMs} from '../typebox/support.js'

const Count = Type.Integer({minimum: 0, maximum: Number.MAX_SAFE_INTEGER})
const Nullable = <T extends TSchema>(schema: T) => Type.Union([schema, Type.Null()])

/**
 * A document another boundary validates, opaque here: only the envelope fields the clients read are checked, and
 * any other property is allowed, which the CLI's conformance check otherwise refuses.
 */
function Opaque<T>(properties: TProperties, description: string) {
  return Type.Unsafe<T>(Type.Object(properties, {additionalProperties: true, description}))
}

/** A change a history sweep tries: a revision against the one before it. */
export const SweepChangeSchema = Type.Object({
  before: Type.String(),
  after: Type.String(),
  title: Type.String(),
  number: Nullable(Type.Integer({description: 'The pull request number its message names, if any.'})),
  kind: Type.Enum(['merge', 'commit', 'pair']),
  date: Type.String(),
  author: Type.Optional(Type.String({description: "Who made it: a commit's author, or the author of the pull request a merge merged."})),
  bot: Type.Optional(
    Type.Boolean({description: 'A bot made it (Renovate, Dependabot, a release bot): it counts for less when ranking projections.'}),
  ),
})

/**
 * A swept projection: `ready`, or skipped because it needs `--trust`, or failed to prepare, or `blocked`: a candidate
 * with a need explore reports as unmet, not swept, its `needs` saying what (each message naming what meets it).
 */
export const SweepProjectionSchema = Type.Object({
  projection: Type.String(),
  status: Type.Enum(['ready', 'trust', 'failed', 'blocked']),
  requiresTrust: Type.Optional(Type.Boolean()),
  error: Type.Optional(Type.String()),
  needs: Type.Optional(
    Type.Array(
      Type.Object({
        kind: Type.String(),
        message: Type.String(),
        blocking: Type.Optional(Type.Boolean()),
        fails: Type.Optional(Type.Boolean()),
      }),
    ),
  ),
})

/** One projection on one change. */
export const SweepCellSchema = Type.Object({
  projection: Type.String(),
  before: Type.String(),
  after: Type.String(),
  status: Type.Enum(['changed', 'unchanged', 'failed']),
  changes: Type.Optional(
    Type.Integer({
      minimum: 0,
      maximum: Number.MAX_SAFE_INTEGER,
      description: 'Its changes as its picture counts them: `counts` totalled, containment counted with the item it holds.',
    }),
  ),
  steps: Type.Optional(Count),
  items: Type.Optional(
    Type.Integer({minimum: 0, maximum: Number.MAX_SAFE_INTEGER, description: 'Items its picture draws: those of either side, each once.'}),
  ),
  counts: Type.Optional(
    Type.Object(
      {
        entities: Dictionary(Count, {description: 'Entity changes by status (`added`, `removed`, `modified`, `unchanged`).'}),
        relationships: Dictionary(Count, {
          description: 'Relationship changes by status, apart from those that only place an entity inside another, counted with it.',
        }),
      },
      {description: 'Its `changes` by collection and status; a status with none is left out.'},
    ),
  ),
  error: Type.Optional(Type.String()),
  stderr: Type.Optional(Type.String({description: "The end of a failed extractor's stderr."})),
  versionOnly: Type.Optional(
    Type.Boolean({
      description:
        'Changed, but only the versions in the definition’s `presentation.versionAttributes` moved (a dependency or action bump). Never set on a cell with `presence`.',
    }),
  ),
  bot: Type.Optional(Type.Boolean({description: "The change is a bot's: it counts a quarter as much when ranking."})),
  presence: Type.Optional(
    Type.Enum(['added', 'removed', 'absent'], {
      description:
        "What the change did to what the projection describes, when it isn't there throughout (`added`, `removed`, or `absent` at both revisions): such a cell isn't judged.",
    }),
  ),
})

/** A history sweep. */
export const SweepSchema = Type.Object({
  id: Type.String(),
  status: Type.Enum(['running', 'completed', 'failed', 'cancelled']),
  error: Nullable(Type.String()),
  changes: Type.Array(SweepChangeSchema),
  projections: Type.Array(SweepProjectionSchema),
  notSwept: Type.Optional(
    Type.Array(Type.Object({projection: Type.String(), extractor: Type.String(), touched: Type.Integer({minimum: 0})}), {
      description:
        "Candidates left out: of an extractor's per-project candidates, the sweep tries the 5 whose files recent changes touched most. Name one to sweep it.",
    }),
  ),
  cells: Type.Array(SweepCellSchema),
})

/** A projection `projections explore` proposes for this repository, as a trial definition. */
export const ExploreCandidateSchema = Type.Object({
  id: Type.String({description: "The trial definition's ID: the built-in extractor's."}),
  title: Type.String(),
  description: Type.String(),
  extractor: Type.String(),
  schema: Type.String(),
  renderer: Type.String(),
  requiresTrust: Type.Boolean(),
  prepares: Type.Optional(Type.Array(Type.String(), {description: "The environment's prepare steps it runs, which need `--trust`."})),
  timeoutMs: Type.Optional(
    Type.Integer({
      minimum: 1,
      maximum: MaxTimeoutMs,
      description:
        "How long its extractor may run, in milliseconds: an adopted candidate's definition's `execution.timeoutMs`, else the proposal's, else the extractor's default.",
    }),
  ),
  basis: Type.Object(
    {
      pattern: Type.String(),
      count: Count,
      examples: Type.Array(Type.String()),
      skipped: Type.Optional(Count),
      file: Type.Optional(Type.String({description: 'The one file a per-file candidate reads, such as a workflow.'})),
    },
    {description: 'Why it was proposed: the detection pattern that matched, how many files and the first few.'},
  ),
  adopted: Nullable(Type.String({description: 'The authored definition that already uses it, if any.'})),
  definition: Opaque<Definition>({}, 'The trial definition, which the runner loads and validates as it does any definition.'),
})

/** A file Adopt would write: its current content (`null` when absent) and new content. */
export const OnboardingFileSchema = Type.Object({
  path: Type.String(),
  before: Nullable(Type.String()),
  after: Type.String(),
  created: Type.Boolean(),
  changed: Type.Boolean(),
})

/** A Before → After pair the repository suggests. */
export const PairSchema = Type.Object({
  before: Type.Optional(Type.String({description: 'Absent for one revision alone.'})),
  after: Type.String(),
  label: Type.String(),
  source: Type.Enum(['bookmark', 'merge-base', 'tag', 'parent', 'working-tree', 'head', 'now'], {
    description: '`now` is your files alone, in a repository without commits.',
  }),
  bookmark: Type.Optional(Type.String({description: "The bookmark's ID, for `source: 'bookmark'`."})),
  identical: Type.Optional(Type.Boolean({description: 'Both sides hold the same files, so the comparison is empty.'})),
  backwards: Type.Optional(Type.Boolean({description: "A bookmark whose After is older than its Before; it's never the default."})),
  error: Type.Optional(Type.String({description: "Why it can't be compared here, for example a ref that doesn't exist."})),
})

/** What a change's picture draws, as its renderer reported it when Adopt drew the change to measure it. */
export const BookmarkDrawnSchema = Type.Object(
  {items: Count, changes: Count},
  {description: "What the change's picture draws (the renderer message `drawn`), when Adopt drew it to measure it."},
)

/** A change Adopt passed over for a bookmark because its picture would be too large to read. */
export const BookmarkSkipSchema = Type.Object({
  projection: Type.String(),
  change: SweepChangeSchema,
  changes: Count,
  drawn: Type.Optional(BookmarkDrawnSchema),
  reason: Type.Enum(['changes', 'steps', 'items'], {
    description:
      'Which bound it exceeds: more changes than a readable picture draws (those its picture draws, `drawn`, else the items its comparison changed), more steps than `rendererLimits.steps`, or more items than `rendererLimits.filterIds`.',
  }),
  message: Type.String(),
})

/** `POST /api/adopt`: an Adopt preview or result. */
export const AdoptResponseSchema = Type.Object({
  files: Type.Array(OnboardingFileSchema),
  digest: Type.String({description: "The files' current contents, which writing must still find."}),
  written: Type.Boolean(),
  adopted: Type.Optional(Type.Array(Type.String())),
  bookmarked: Type.Optional(
    Type.Array(
      Type.Object({id: Type.String(), projection: Type.String(), change: SweepChangeSchema, drawn: Type.Optional(BookmarkDrawnSchema)}),
    ),
  ),
  skipped: Type.Optional(Type.Array(BookmarkSkipSchema)),
  blocked: Type.Optional(
    Type.Array(Type.Object({projection: Type.String(), error: Type.String()}), {
      description: 'Candidates named that it left out: every extraction the latest sweep made of each failed, the first error saying why.',
    }),
  ),
})

/** `GET /api/explore`. */
export const ExploreResponseSchema = Type.Object({
  session: Type.Boolean({
    description: 'Whether this Inspector is an explore session (no projections yet), whose candidates every revision defines.',
  }),
  candidates: Type.Array(ExploreCandidateSchema),
  notProposed: Type.Optional(
    Type.Array(Type.Object({projection: Type.String(), extractor: Type.String(), project: Type.String(), reason: Type.String()}), {
      description:
        'Projects explore found but didn’t propose, each with the reason: a Rust workspace’s library crates past the 50 it proposes.',
    }),
  ),
})

/** `POST /api/sweep` starting a sweep. */
export const SweepStartResponseSchema = Type.Object({id: Type.String(), status: Type.Literal('running')})

/** `GET /api/sweep`, and `POST /api/sweep` cancelling one: the latest sweep, or `null` before one starts. */
export const SweepResponseSchema = Type.Object({sweep: Nullable(SweepSchema)})

/**
 * `GET /api/pairs`: what the runner offers as Before → After pairs: `HEAD` and the default branch, their merge base,
 * the bookmarks (or `bookmarksError`), tags and branches, the suggestions in the order the default is chosen from,
 * and `default`, the pair a projection opens on. Commits are full hashes; dates are ISO 8601.
 */
export const PairsResponseSchema = Type.Object({
  head: Type.Object({commit: Nullable(Type.String()), branch: Nullable(Type.String()), dirty: Type.Boolean()}),
  defaultBranch: Nullable(Type.String()),
  mergeBase: Nullable(Type.String()),
  bookmarks: Type.Array(
    Type.Object({id: Type.String(), title: Type.String(), projectionId: Type.String(), before: Type.String(), after: Type.String()}),
  ),
  tags: Type.Array(Type.Object({name: Type.String(), commit: Type.String(), date: Type.String()})),
  branches: Type.Array(Type.Object({name: Type.String(), commit: Type.String(), date: Type.String(), current: Type.Boolean()})),
  suggestions: Type.Array(PairSchema),
  default: PairSchema,
  bookmarksError: Type.Optional(Type.String()),
})

/** One side of a described view, named for people (`GET /api/view`). */
export const ViewSideSchema = Type.Object({
  ref: Type.String({description: 'The ref the pair names: a branch, tag, commit or `working-tree`.'}),
  kind: Type.Enum(['working-tree', 'branch', 'tag', 'merge-base', 'commit']),
  name: Type.String({description: '`main`, `v1.0`, `Working tree`, `merge base with main`, or a short commit.'}),
  detail: Type.String({description: 'The rest: `"Add auth package" · 2 days ago`, or `1 untracked`.'}),
  text: Type.String({description: 'The name and detail: `main · "Add auth package" · 2 days ago`.'}),
  icon: Type.String({description: "A codicon for the side's kind."}),
  title: Type.String({description: 'The text and the full commit, for a tooltip.'}),
  commit: Nullable(Type.String()),
  subject: Nullable(Type.String()),
  date: Nullable(Type.String({description: 'ISO 8601 committer date.'})),
})

/** A choice as a list offers it: whether it applies here, and why not. */
export const ViewChoiceListingSchema = Type.Object({
  id: Type.String(),
  name: Type.String(),
  detail: Type.String(),
  icon: Type.String(),
  meaning: Type.String({description: 'What the choice is for, in a sentence.'}),
  fact: Type.String({description: 'A short fact that fits a side bar: `3 commits`, `1 file`, a short commit, or `unavailable`.'}),
  available: Type.Boolean(),
  reason: Nullable(Type.String({description: "Why it doesn't apply here."})),
  pair: Nullable(Type.Object({before: Nullable(Type.String()), after: Type.String()})),
  selected: Type.Boolean(),
})

/**
 * `GET /api/view`: what a view shows, described once for every surface: the choice, both sides named, the default
 * branch and merge base, the commits between the sides, the definition applied and the comparison modes in order.
 */
export const ViewDescriptionSchema = Type.Object({
  choice: Type.Object({
    id: Type.String({
      description:
        '`now`, `uncommitted`, `branch`, `last-commit`, `release`, `bookmark:<id>`, `pr:<n>`, `pair:<before>..<after>`, `custom` or `document`.',
    }),
    name: Type.String({description: '`Branch changes`.'}),
    detail: Type.String({description: '`main → your files · 3 commits`.'}),
    text: Type.String({description: 'The name and detail: `Branch changes · main → your files · 3 commits`.'}),
    icon: Type.String(),
    title: Type.String({description: 'The text and the pair, for a tooltip.'}),
    meaning: Type.String(),
    fact: Type.String(),
    size: Nullable(Type.String({description: 'What it adds up to: `3 commits + 1 uncommitted` (Branch changes), `2 files uncommitted`.'})),
    pairTitle: Nullable(Type.String({description: "A pull request's or found pair's title, which the repository can't name again."})),
    automatic: Type.Boolean({description: "The host's opening choice: none was asked for, or the one asked for doesn't apply here."}),
  }),
  requested: Type.Optional(
    Type.Object(
      {id: Type.String(), name: Type.String(), reason: Type.String()},
      {description: "The choice asked for that doesn't apply here, and why; the description is the opening choice's."},
    ),
  ),
  pair: Type.Object({before: Nullable(Type.String()), after: Type.String()}),
  before: Nullable(ViewSideSchema),
  after: ViewSideSchema,
  base: Type.Object({
    ref: Nullable(Type.String({description: 'The default branch, by the one policy every surface uses.'})),
    commit: Nullable(Type.String()),
    mergeBase: Nullable(Type.String({description: "`HEAD`'s merge base with the default branch, on another branch."})),
    headMergeBase: Nullable(
      Type.String({description: "`HEAD`'s merge base with the default branch wherever `HEAD` is: on it, on another branch or detached."}),
    ),
    ahead: Nullable(Count),
  }),
  head: Type.Object({commit: Nullable(Type.String()), branch: Nullable(Type.String()), dirty: Type.Boolean()}),
  uncommitted: Type.Object({changed: Count, untracked: Count}),
  commits: Nullable(Count),
  single: Type.Boolean({description: 'One revision: nothing is compared.'}),
  backwards: Type.Boolean({description: 'After is older than Before.'}),
  pinned: Type.Boolean(),
  definition: Type.Object({
    source: Type.Enum(['working-tree', 'revision', 'document', 'scenario']),
    revision: Type.Optional(Type.String()),
    scenario: Type.Optional(Type.String()),
    edits: Type.Optional(Nullable(Type.Enum(['edited', 'new']))),
    editsKey: Type.Optional(Nullable(Type.String({description: 'Changes whenever the edits do.'}))),
    applied: Type.Optional(Type.Boolean({description: "Whether the projection's uncommitted edits are applied."})),
    text: Type.String({description: "The definition applied, in words: `HEAD's: the definition's uncommitted edits are not applied`."}),
  }),
  modes: Type.Array(Type.Object({id: Type.String(), label: Type.String()}), {
    description: 'Every comparison mode, in the order hosts offer them.',
  }),
  text: Type.String({description: 'The one-line label, as verbose as asked (`verbosity`).'}),
  choices: Type.Optional(Type.Array(ViewChoiceListingSchema)),
})

/** `GET /api/files`: the trees of two sides and the repository-relative files that differ between them. */
export const FilesResponseSchema = Type.Object({
  from: Type.String({description: "`from`'s Git tree: the working tree's is the tree `git add -A` would commit."}),
  to: Type.String(),
  files: Type.Array(Type.String()),
  prefix: Type.String({description: "The project's directory in the repository (`packages/app`), or empty at its root."}),
})

/** `GET /api/scoped-tree`: a scope's identity in a tree, as local execution records `scopedTree`. */
export const ScopedTreeResponseSchema = Type.Object({scopedTree: Type.String()})

/** `GET /api/definition-edits`: each projection's uncommitted edits, by ID; projections without any are absent. */
export const DefinitionEditsResponseSchema = Type.Object({
  edits: Dictionary(
    Type.Object({
      state: Type.Enum(['edited', 'new'], {description: "`new`: `HEAD` doesn't have the definition."}),
      key: Nullable(Type.String({description: "An edited projection's edits: it changes whenever they do."})),
    }),
  ),
  prefix: Type.String(),
})

/** An open pull request, as `GET /api/pulls` lists it. */
export const PullRequestSchema = Type.Object({
  number: Count,
  title: Type.String(),
  headRefName: Type.String(),
  baseRefName: Type.String(),
  headRefOid: Type.String(),
  isDraft: Type.Boolean(),
  author: Nullable(Type.String()),
})

/** `GET /api/pulls`: the open pull requests, from the GitHub CLI, or why they can't be listed. */
export const PullsResponseSchema = Type.Object({
  available: Type.Boolean(),
  reason: Type.Optional(Type.String()),
  pulls: Type.Array(PullRequestSchema),
  branch: Type.Union([Count, Type.Null()], {description: 'The open pull request whose head is the current branch.'}),
})

/** `POST /api/pulls/pair`: the pair a pull request compares here, its head fetched when it wasn't. */
export const PullPairResponseSchema = Type.Object({before: Type.String(), after: Type.String()})

/** What using a listed definition requires, by its `id`, and what its custom renderer offers. */
export const DefinitionPolicySchema = Type.Object({
  id: Type.String(),
  requiresTrust: Type.Boolean({description: 'Whether its extractor runs repository code.'}),
  rendererRequiresTrust: Type.Boolean({description: 'Whether its custom renderer needs explicit trust.'}),
  rendererDevServer: Type.Optional(
    Type.String({description: "The working tree's custom renderer's development server, offered only with `--trust`."}),
  ),
  scenarios: Type.Optional(Type.String({description: "Its renderer package's sample scenarios file, relative to the repository."})),
})

/**
 * `GET /api/definitions`: the definitions at a revision (`ref`) with their policies, its comparator files (`rules`) and
 * the definition files that don't load (`invalid`). `setup` is present when the working tree defines no projections of
 * its own, so the definitions are the built-in defaults.
 */
export const DefinitionsResponseSchema = Type.Object({
  definitions: Type.Array(Opaque<Definition>({id: Type.String()}, 'A definition, which the runner validated when it loaded it.')),
  policies: Type.Array(DefinitionPolicySchema),
  rules: Type.Array(Type.String({description: 'A comparator file, relative to the repository.'})),
  invalid: Type.Array(InvalidDefinitionSchema),
  ref: Type.String(),
  commit: Type.Optional(Type.String({description: 'The commit a symbolic revision (`HEAD`, a branch) names now.'})),
  executionAuthorized: Type.Boolean({description: "Whether the runner may run the repository's extractor code (`--trust`)."}),
  setup: Type.Optional(
    Type.Object(
      {command: Type.String(), prompt: Type.String()},
      {description: 'How to make a projection: the command, and a prompt for a coding agent.'},
    ),
  ),
})

/** `POST /api/definition`: what saving parts writes (`dryRun`), or wrote. */
export const DefinitionSaveResponseSchema = Type.Object({
  path: Type.String({description: 'The definition file, relative to the repository.'}),
  before: Type.String(),
  after: Type.String(),
  digest: Type.String({description: "The file's digest before saving; pass it back to save exactly this preview."}),
  changed: Type.Boolean(),
  written: Type.Boolean(),
})

/**
 * `GET /api/changes`: what changed in the working tree since a generation (`definitions`, `working-tree`,
 * `extractor:<id>`, `renderer:<id>`, `comparator:<id>`); `complete` is false when the runner no longer knows every
 * change since then.
 */
export const ChangesResponseSchema = Type.Object({
  generation: Count,
  changes: Type.Array(Type.String()),
  complete: Type.Boolean(),
  tree: Type.Optional(Type.String({description: "The working tree's identity at `generation`."})),
})

/** `GET /api/fixtures/changes`: the fixtures generation. */
export const FixturesChangesResponseSchema = Type.Object({generation: Count})

/** `GET /api/document`: the saved document an offline Inspector presents, or `null`. */
export const DocumentResponseSchema = Type.Object({
  document: Nullable(
    Opaque<ExtractionDocument | ComparisonDocument>(
      {format: Type.Enum(['projections.extraction', 'projections.comparison']), version: Type.Literal(0)},
      'A saved document, which the runner validated when it loaded it.',
    ),
  ),
})

/**
 * `POST /api/jobs`, `POST /api/enforce`, `GET /api/jobs/:id` and `POST /api/jobs/:id/cancel`: an extraction,
 * comparison or enforcement job. While `running` it has no document yet; once `completed` it has the `extraction`,
 * `comparison` or `enforcement` it collected, and a `failed` one says why in `diagnostics`.
 */
export const JobResponseSchema = Type.Object({
  id: Type.String(),
  status: Type.Enum(['running', 'completed', 'failed', 'cancelled']),
  outputs: Type.Array(
    Type.Object(
      {ref: Type.String(), stdout: Type.String(), stderr: Type.String()},
      {description: "An extractor's output, by the ref it ran on."},
    ),
  ),
  diagnostics: Type.Array(Opaque<Diagnostic>({message: Type.String()}, 'A diagnostic, such as why the job failed.')),
  notices: Type.Optional(Type.Array(Type.String())),
  extraction: Type.Optional(
    Opaque<ExtractionDocument>(
      {format: Type.Literal('projections.extraction'), version: Type.Literal(0)},
      'The extraction document an extraction job collected.',
    ),
  ),
  comparison: Type.Optional(
    Opaque<ComparisonDocument>(
      {format: Type.Literal('projections.comparison'), version: Type.Literal(0)},
      'The comparison document a comparison job collected.',
    ),
  ),
  verification: Type.Optional(
    Opaque<Verification>(
      {format: Type.Literal('projections.verification'), version: Type.Literal(0)},
      "What enforcing the projection's structural rules found in the extraction, when it has a rules file at the revision whose definition extracted it. Absent when it has none, and when the rules couldn't be enforced (`verificationDiagnostics` says why).",
    ),
  ),
  verificationDiagnostics: Type.Optional(
    Type.Array(
      Opaque<Diagnostic>(
        {message: Type.String()},
        "Why the projection's structural rules couldn't be enforced: an invalid rules file, say.",
      ),
    ),
  ),
  enforcement: Type.Optional(
    Opaque<{enforcement: string; projections: unknown[]}>(
      {enforcement: Type.String(), projections: Type.Array(Type.Unknown())},
      "What an enforcement job (`POST /api/enforce`) found: how the rules stand overall, and each projection's verification with its problems at their places, or why its rules couldn't be enforced.",
    ),
  ),
})

/** Each decoded response by name: the request it answers and its schema. */
export const runnerResponses = {
  adopt: {request: 'POST /api/adopt', schema: AdoptResponseSchema},
  explore: {request: 'GET /api/explore', schema: ExploreResponseSchema},
  sweepStart: {request: 'POST /api/sweep', schema: SweepStartResponseSchema},
  sweep: {request: 'GET /api/sweep', schema: SweepResponseSchema},
  pairs: {request: 'GET /api/pairs', schema: PairsResponseSchema},
  view: {request: 'GET /api/view', schema: ViewDescriptionSchema},
  files: {request: 'GET /api/files', schema: FilesResponseSchema},
  scopedTree: {request: 'GET /api/scoped-tree', schema: ScopedTreeResponseSchema},
  definitionEdits: {request: 'GET /api/definition-edits', schema: DefinitionEditsResponseSchema},
  pulls: {request: 'GET /api/pulls', schema: PullsResponseSchema},
  pullPair: {request: 'POST /api/pulls/pair', schema: PullPairResponseSchema},
  definitions: {request: 'GET /api/definitions', schema: DefinitionsResponseSchema},
  definitionSave: {request: 'POST /api/definition', schema: DefinitionSaveResponseSchema},
  changes: {request: 'GET /api/changes', schema: ChangesResponseSchema},
  fixturesChanges: {request: 'GET /api/fixtures/changes', schema: FixturesChangesResponseSchema},
  document: {request: 'GET /api/document', schema: DocumentResponseSchema},
  job: {request: 'GET /api/jobs/:id', schema: JobResponseSchema},
} as const satisfies Record<string, {request: string; schema: TSchema}>

/** The name of a decoded runner response, such as `explore`. */
export type RunnerResponseName = keyof typeof runnerResponses
/** The decoded type of the runner response `N`. */
export type RunnerResponse<N extends RunnerResponseName> = Static<(typeof runnerResponses)[N]['schema']>

/** A change a history sweep tries: a revision against the one before it. */
export type SweepChange = Static<typeof SweepChangeSchema>
/** A swept projection: `ready`, or skipped because it needs `--trust`, or failed to prepare. */
export type SweepProjection = Static<typeof SweepProjectionSchema>
/** One projection on one change of a history sweep. */
export type SweepCell = Static<typeof SweepCellSchema>
/** A history sweep (`GET /api/sweep`). */
export type Sweep = Static<typeof SweepSchema>
/** A projection `projections explore` proposes for this repository, as a trial definition. */
export type ExploreCandidate = Static<typeof ExploreCandidateSchema>
/** The explore candidates (`GET /api/explore`), and whether this is an explore session. */
export type ExploreCandidates = Static<typeof ExploreResponseSchema>
/** A file Adopt would write: its current content (`null` when absent) and new content. */
export type OnboardingFile = Static<typeof OnboardingFileSchema>
/** An Adopt preview or result (`POST /api/adopt`). */
export type OnboardingWrite = Static<typeof AdoptResponseSchema>
/** A Before → After pair the repository suggests. */
export type Pair = Static<typeof PairSchema>
/** What the runner offers as Before → After pairs (`GET /api/pairs`). */
export type Pairs = Static<typeof PairsResponseSchema>
/** What a view shows, described once for every surface (`GET /api/view`). */
export type ViewDescription = Static<typeof ViewDescriptionSchema>
/** One side of a described view. */
export type ViewSide = Static<typeof ViewSideSchema>
/** An open pull request (`GET /api/pulls`). */
export type PullRequest = Static<typeof PullRequestSchema>
/** A choice as a list offers it (`GET /api/view?choices`). */
export type ViewChoiceListing = Static<typeof ViewChoiceListingSchema>
/** What using a listed definition requires (`GET /api/definitions`' `policies`). */
export type DefinitionPolicy = Static<typeof DefinitionPolicySchema>
/** The definitions at a revision, their policies and the files that don't load (`GET /api/definitions`). */
export type Definitions = Static<typeof DefinitionsResponseSchema>
/** What saving definition parts writes, or wrote (`POST /api/definition`). */
export type DefinitionSave = Static<typeof DefinitionSaveResponseSchema>
/** What changed in the working tree since a generation (`GET /api/changes`). */
export type WorkspaceChanges = Static<typeof ChangesResponseSchema>

/** The generated `internal/runner-api.json`: each response's schema as the `$defs` entry of its name. */
export function runnerApiSchema(): Record<string, unknown> {
  return {
    $schema: 'https://json-schema.org/draft/2020-12/schema',
    title: 'Projections local runner API responses (internal)',
    description:
      'Generated from packages/schemas/src/runner/api.ts; internal and unversioned, never published. Each $defs entry is one response, and x-request names the request it answers.',
    $defs: Object.fromEntries(
      Object.entries(runnerResponses).map(([name, {request, schema}]) => [
        name,
        // eslint-disable-next-line unicorn/prefer-structured-clone -- the schema's JSON form, not a clone: drops TypeBox's non-JSON keys and undefined values
        {'x-request': request, ...JSON.parse(JSON.stringify(schema))},
      ]),
    ),
  }
}
