// The documents the CLI prints with `--json` (or writes with `--output`), each published as `cli/<name>/v0.json`.
// Every document but `validate`'s carries `format` (its kind) and `version`. Objects are closed, so a field the CLI
// adds fails `packages/cli/test/json-output.test.mjs` until it is declared here.
//
// Extension points: a shape another change will grow is its own `$defs` entry, so that change edits one place:
// a sweep cell's status (`cli/sweep#/$defs/cellStatus`), a swept projection with its tally (`cli/sweep#/$defs/projection`,
// which is also what a streamed sweep prints per projection), the sweep's notes (`cli/sweep#/$defs/note`) and
// adopt's notes (`cli/adopt#/$defs/note`).
import Type, {type Static} from 'typebox'
import {CliDiagnosticSchema, type CliErrorReportSchema, CliErrorSchema, Count, Document, InvalidDefinitionSchema} from './cli-common.js'
import {
  CandidateSchema,
  CliAdoptSchema,
  CliExploreSchema,
  CliSweepLineSchema,
  CliSweepSchema,
  type SweepCellSchema,
  type SweepNotSweptSchema,
  type SweepChangeSchema,
  type SweepProjectionSchema,
} from './cli-explore.js'
import {
  type CheckStepSchema,
  type RulesProblemSchema,
  CliCachePruneSchema,
  CliCheckSchema,
  CliDoctorSchema,
  CliPrepareSchema,
  CliWorkspaceCleanSchema,
  CliWorkspacesSchema,
  type EnvironmentReportSchema,
  type WorkspaceSchema,
} from './cli-environment.js'
import {CliScreenshotSchema, CliViewSchema} from './cli-viewer.js'
import {DefinitionSchema, Identifier, RendererReference} from './definition.js'
import {ComparisonDocumentSchema, ExtractionDocumentSchema, RevisionSchema} from './documents.js'
import {annotated, Closed, define, Dictionary, MaxTimeoutMs} from './support.js'
import {VerificationSchema} from './verification.js'

export * from './cli-common.js'
export * from './cli-environment.js'
export * from './cli-explore.js'
export * from './cli-viewer.js'

// Definitions ----------------------------------------------------------------------------------------------------

/** The JSON Schema of `projections.list`, what `projections list --json` prints. */
export const CliListSchema = define(
  'cli/list',
  undefined,
  Document(
    'projections.list',
    {
      revision: annotated(RevisionSchema, {description: 'The revision whose definitions are listed.'}),
      projections: Type.Array(
        Closed({
          id: Identifier,
          title: Type.String(),
          renderer: RendererReference,
          requiresTrust: Type.Boolean({description: 'Whether its extractor runs repository code.'}),
          rendererRequiresTrust: Type.Boolean({description: 'Whether its custom renderer needs explicit trust.'}),
          source: Type.Union([Type.Literal('defined'), Type.Literal('default')], {
            description:
              'Where it comes from: `defined`, a definition file in the repository, or `default`, a built-in default that stands in while the listed revision has no definition files.',
          }),
          definition: DefinitionSchema,
        }),
      ),
      invalid: Type.Array(InvalidDefinitionSchema),
      defaults: Type.Boolean({
        description: 'Whether the projections are the built-in defaults, because the working tree defines none of its own.',
      }),
      builtIns: Type.Optional(
        Type.Array(CandidateSchema, {
          description:
            "For the working tree, the built-in projections that apply to the repository but aren't among `projections`, as `projections explore --list` proposes them: none is defined, and adopting one (`projections adopt <id>`) writes its definition.",
        }),
      ),
    },
    {description: 'The projections a revision defines, read without running anything (`projections list --json`).'},
  ),
)

// Batches --------------------------------------------------------------------------------------------------------

/** The JSON Schema of one batch result, `cli/batch#/$defs/result`. */
export const BatchResultSchema = define(
  'cli/batch',
  'result',
  Closed(
    {
      id: Type.String({description: 'The projection or bookmark, as requested: an error keeps an ID that names neither.'}),
      status: Type.Enum(['extracted', 'changed', 'unchanged', 'head-only', 'base-only', 'error'], {
        description:
          '`extracted` (show), `changed` or `unchanged` (compared), `head-only` or `base-only` (one revision defines it, shown alone), or `error`.',
      }),
      projectionId: Type.Optional(
        annotated(Identifier, {description: "A bookmark's projection, for `bookmark run`, whose `id` is the bookmark's."}),
      ),
      extraction: Type.Optional(ExtractionDocumentSchema),
      comparison: Type.Optional(ComparisonDocumentSchema),
      notices: Type.Optional(Type.Array(Type.String())),
      review: Type.Optional(
        Closed(
          {reviewable: Count, content: Count, identity: Count, variation: Count},
          {description: "The engine's review counts of a comparison."},
        ),
      ),
      diagnostics: Type.Optional(Type.Array(CliDiagnosticSchema, {description: 'Why it failed, for `error`.'})),
      definition: Type.Optional(annotated(DefinitionSchema, {description: 'Its definition, for `error` once it resolved.'})),
      verification: Type.Optional(
        annotated(VerificationSchema, {
          description: "What enforcing the projection's structural rules found in its extraction (`show --all`), when it has a rules file.",
        }),
      ),
      verificationDiagnostics: Type.Optional(
        Type.Array(CliDiagnosticSchema, {description: "Why the projection's rules couldn't be enforced: an invalid rules file, say."}),
      ),
    },
    {description: "One projection's (or bookmark's) result: its document, or why it failed."},
  ),
)

/** The JSON Schema of `projections.batch`, what `show --all`, `compare --all` and `bookmark run` print with `--json` or write with `--output`. */
export const CliBatchSchema = define(
  'cli/batch',
  undefined,
  Document(
    'projections.batch',
    {
      operation: Type.Enum(['show', 'compare', 'bookmarks']),
      results: Type.Array(BatchResultSchema, {description: 'Ordered by ID.'}),
      failed: annotated(Count, {description: 'Results whose status is `error`.'}),
    },
    {description: 'Every projection (or bookmark) at once: `show --all`, `compare --all` and `bookmark run` with `--json` or `--output`.'},
  ),
)

/** The JSON Schema of `projections.enforce`, what `projections enforce --json` prints. */
export const CliEnforceSchema = define(
  'cli/enforce',
  undefined,
  Document(
    'projections.enforce',
    {
      enforcement: Type.Enum(['pass', 'warn', 'fail'], {
        description: "`fail` when any projection's is, `warn` when any warns, else `pass`.",
      }),
      projections: Type.Array(
        Type.Union([
          VerificationSchema,
          Closed(
            {
              projection: Identifier,
              rules: Closed({path: Type.String()}),
              enforcement: Type.Literal('fail'),
              error: CliDiagnosticSchema,
            },
            {description: "A projection whose rules couldn't be enforced: its extraction failed, or its rules file is invalid."},
          ),
        ]),
      ),
    },
    {description: "Structural verification of one revision: each selected projection's verification document."},
  ),
)

/** The JSON Schema of `projections.pull-request`, what `projections pr --json` prints. */
export const CliPullRequestSchema = define(
  'cli/pull-request',
  undefined,
  Document(
    'projections.pull-request',
    {
      repository: Type.String({description: '`owner/name`.'}),
      number: Count,
      url: Type.String(),
      base: Type.String(),
      head: Type.String(),
      mergeBase: Type.String(),
      fork: Type.Boolean(),
      execution: Type.Literal('untrusted'),
      definition: Type.Literal('base'),
      changedProjections: Type.Array(Closed({id: Identifier, notices: Type.Array(Type.String())})),
      comparisons: CliBatchSchema,
    },
    {description: "A pull request reviewed without running its code, with the base's definitions (`projections pr --json`)."},
  ),
)

// Extractors -----------------------------------------------------------------------------------------------------

const ExtractorProperties = {
  id: Identifier,
  title: Type.String(),
  description: Type.String(),
  schema: Type.String({description: 'The domain schema its extractions use, such as `graph/v0`.'}),
  renderer: Type.String({description: 'The built-in renderer its definition template uses.'}),
  trust: Type.Enum(['none', 'when-executing-tools'], {description: 'Whether it runs repository code (anything but `none`).'}),
  access: Type.Enum(['files', 'checkout'], {description: 'File reads only, or a checkout.'}),
  determinism: Type.Enum(['pure', 'environmental', 'observed']),
  inputs: Dictionary(Type.String(), {description: 'Its inputs, each with what it means.'}),
  template: annotated(DefinitionSchema, {description: 'The definition `projections init --extractor` writes.'}),
  detects: Type.Array(Type.String(), {description: 'The file patterns that mean it may apply.'}),
  relevance: Type.Array(Type.String(), {
    description:
      "Its default relevance hints for its template's inputs: globs, relative to the project, naming the files whose changes may change what it shows. A definition without `relevance` gets these for its own inputs; empty when any file may.",
  }),
  configuration: Type.Optional(
    Type.Array(Type.String(), {
      description:
        "Its own configuration globs for its template's inputs: relative to the project, naming repository files that shape what it produces without being what it describes, such as an OpenRewrite recipe. Each extraction records their digests with those of its definition's `configuration`; empty when it reads none.",
    }),
  ),
  timeoutMs: Type.Integer({
    minimum: 1,
    maximum: MaxTimeoutMs,
    description: 'How long it may run, in milliseconds, when its definition sets no `execution.timeoutMs`.',
  }),
}

/** The JSON Schema of a built-in extractor, `cli/extractors#/$defs/extractor`. */
export const ExtractorDescriptorSchema = define('cli/extractors', 'extractor', Closed(ExtractorProperties))

/** The JSON Schema of `projections.extractors`, what `projections extractor list --json` prints. */
export const CliExtractorsSchema = define(
  'cli/extractors',
  undefined,
  Document(
    'projections.extractors',
    {extractors: Type.Array(ExtractorDescriptorSchema)},
    {description: 'The built-in extractors (`projections extractor list --json`).'},
  ),
)

/** The JSON Schema of `projections.extractor`, what `projections extractor view <id> --json` prints. */
export const CliExtractorSchema = define(
  'cli/extractor',
  undefined,
  Document('projections.extractor', ExtractorProperties, {
    description: 'One built-in extractor: its inputs, schema, renderer and definition template (`projections extractor view --json`).',
  }),
)

// Validate -------------------------------------------------------------------------------------------------------

/** The JSON Schema of what `projections validate --json` prints. Its `format` is the validated document's, so it has no kind of its own. */
export const CliValidationSchema = define(
  'cli/validation',
  undefined,
  Closed(
    {
      valid: Type.Literal(true),
      format: Type.Enum(['projections.extraction', 'projections.comparison', 'projections.scenarios', 'extraction'], {
        description: 'What was validated: a saved extraction, a saved comparison, scenarios, or a bare extraction.',
      }),
      scenarios: Type.Optional(annotated(Count, {description: 'The scenarios, for `projections.scenarios`.'})),
      reproduced: Type.Optional(
        Type.Literal(false, {
          description:
            "A comparison its comparator wasn't rerun to reproduce, only checked against its extractions: a custom comparator's without `--comparator`, or another CLI version's default or built-in comparator's.",
        }),
      ),
      notices: Type.Optional(
        Type.Array(Type.String(), {
          description: "A comparison not reproduced: its notices, which say why when another CLI version's comparator made it.",
        }),
      ),
    },
    {description: 'A valid saved extraction, comparison or scenarios document (`projections validate --json`).'},
  ),
)

/** Every CLI document, by schema name; `packages/cli/test/json-output.test.mjs` validates the CLI's output against them. */
export const cliSchemaDocuments = [
  {name: 'cli/adopt', title: 'CLI adopt', schema: CliAdoptSchema},
  {name: 'cli/batch', title: 'CLI batch', schema: CliBatchSchema},
  {name: 'cli/cache-prune', title: 'CLI cache prune', schema: CliCachePruneSchema},
  {name: 'cli/check', title: 'CLI check', schema: CliCheckSchema},
  {name: 'cli/doctor', title: 'CLI doctor', schema: CliDoctorSchema},
  {name: 'cli/enforce', title: 'CLI enforce', schema: CliEnforceSchema},
  {name: 'cli/error', title: 'CLI error', schema: CliErrorSchema},
  {name: 'cli/explore', title: 'CLI explore candidates', schema: CliExploreSchema},
  {name: 'cli/extractor', title: 'CLI extractor', schema: CliExtractorSchema},
  {name: 'cli/extractors', title: 'CLI extractor list', schema: CliExtractorsSchema},
  {name: 'cli/list', title: 'CLI list', schema: CliListSchema},
  {name: 'cli/prepare', title: 'CLI prepare', schema: CliPrepareSchema},
  {name: 'cli/pull-request', title: 'CLI pull request review', schema: CliPullRequestSchema},
  {name: 'cli/screenshot', title: 'CLI viewer screenshot', schema: CliScreenshotSchema},
  {name: 'cli/sweep', title: 'CLI sweep', schema: CliSweepSchema},
  {name: 'cli/sweep-line', title: 'CLI sweep line', schema: CliSweepLineSchema},
  {name: 'cli/validation', title: 'CLI validation', schema: CliValidationSchema},
  {name: 'cli/view', title: 'CLI viewer', schema: CliViewSchema},
  {name: 'cli/workspace-clean', title: 'CLI workspace clean', schema: CliWorkspaceCleanSchema},
  {name: 'cli/workspaces', title: 'CLI workspace list', schema: CliWorkspacesSchema},
]

/** A `projections.error` document: what a command run with `--json` or `--output` prints when it fails. */
export type CliError = Static<typeof CliErrorSchema>
/** A failure report: a stable code, the message, diagnostics, and optionally a hint and an extractor's stderr. */
export type CliErrorReport = Static<typeof CliErrorReportSchema>
/** One problem the engine or runner found, in a failure report or a batch result. */
export type CliDiagnostic = Static<typeof CliDiagnosticSchema>
/** The `projections.list` document `projections list --json` prints. */
export type CliList = Static<typeof CliListSchema>
/** A definition file that doesn't load, as `projections list --json` lists it. */
export type InvalidDefinition = Static<typeof InvalidDefinitionSchema>
/** A built-in projection `projections explore` proposes, as a trial definition. */
export type Candidate = Static<typeof CandidateSchema>
/** The `projections.explore` document `projections explore --list --json` prints. */
export type CliExplore = Static<typeof CliExploreSchema>
/** A change a sweep tries: a revision compared with the one before it. */
export type SweepChange = Static<typeof SweepChangeSchema>
/** One swept projection: its status and, once ready, its tally over the swept changes. */
export type SweepProjection = Static<typeof SweepProjectionSchema>
/** One projection on one swept change: its comparison counts, or why it failed. */
export type SweepCell = Static<typeof SweepCellSchema>
/** A candidate a sweep left out, and how many swept changes touched its project. */
export type SweepNotSwept = Static<typeof SweepNotSweptSchema>
/** The `projections.sweep` document `projections explore --sweep --json` prints. */
export type CliSweep = Static<typeof CliSweepSchema>
/** One line `projections explore --sweep --json-lines` prints: `start`, `cell`, `projection` or `summary`. */
export type CliSweepLine = Static<typeof CliSweepLineSchema>
/** The `projections.adopt` document `projections adopt --json` prints. */
export type CliAdopt = Static<typeof CliAdoptSchema>
/** One step of a projection's check: its status and message, and any error, details or renderer checks. */
export type CheckStep = Static<typeof CheckStepSchema>
/** A structural verification's finding as an editor's problem: its rule, SARIF level, message and place. */
export type RulesProblem = Static<typeof RulesProblemSchema>
/** The `projections.check` document `projections check --json` prints. */
export type CliCheck = Static<typeof CliCheckSchema>
/** A workspace Projections keeps for the repository, as `projections workspace list --json` lists it. */
export type Workspace = Static<typeof WorkspaceSchema>
/** The `projections.workspaces` document `projections workspace list --json` prints. */
export type CliWorkspaces = Static<typeof CliWorkspacesSchema>
/** The `projections.workspace-clean` document `projections workspace clean --json` prints. */
export type CliWorkspaceClean = Static<typeof CliWorkspaceCleanSchema>
/** The `projections.cache-prune` document `projections cache prune --json` prints. */
export type CliCachePrune = Static<typeof CliCachePruneSchema>
/** The environment a `projections.doctor` document reports: declared, prepared and missing, and the workspace strategy. */
export type EnvironmentReport = Static<typeof EnvironmentReportSchema>
/** The `projections.doctor` document `projections doctor --json` prints. */
export type CliDoctor = Static<typeof CliDoctorSchema>
/** The `projections.prepare` document `projections prepare --json` prints. */
export type CliPrepare = Static<typeof CliPrepareSchema>
/** One projection's (or bookmark's) result in a `projections.batch` document. */
export type BatchResult = Static<typeof BatchResultSchema>
/** The `projections.batch` document `show --all`, `compare --all` and `bookmark run` print with `--json` or write with `--output`. */
export type CliBatch = Static<typeof CliBatchSchema>
/** The `projections.enforce` document `projections enforce --json` prints. */
export type CliEnforce = Static<typeof CliEnforceSchema>
/** The `projections.pull-request` document `projections pr --json` prints. */
export type CliPullRequest = Static<typeof CliPullRequestSchema>
/** A built-in extractor, as `projections extractor list --json` lists it. */
export type ExtractorDescriptor = Static<typeof ExtractorDescriptorSchema>
/** The `projections.extractors` document `projections extractor list --json` prints. */
export type CliExtractors = Static<typeof CliExtractorsSchema>
/** The `projections.extractor` document `projections extractor view --json` prints. */
export type CliExtractor = Static<typeof CliExtractorSchema>
/** What `projections validate --json` prints for a valid document. */
export type CliValidation = Static<typeof CliValidationSchema>
/** The `projections.view` document `projections view show`, `current` and `refresh` print with `--json`, or the viewer's refusal. */
export type CliView = Static<typeof CliViewSchema>
/** The `projections.screenshot` document `projections view screenshot --json` prints, or the viewer's refusal. */
export type CliScreenshot = Static<typeof CliScreenshotSchema>
