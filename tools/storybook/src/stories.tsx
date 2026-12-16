// Shared story arguments, loaders and consumer content for both UIs' stories.
import type {ReactNode} from 'react'
import type {Extraction, Verification, VerificationResult} from '@githubnext/projections-schemas'
import {
  encodeTarget,
  propertyPath,
  useProjectionAnchor,
  type ComparisonMode,
  type ProjectionController,
  type ProjectionSelection,
  type TargetAnnotation,
} from '@githubnext/projections-host'
import {fixture, fixtures, fixturesOf, prepareFixture, type Fixture, type PreparedFixture} from './fixtures.js'
import {loadRuntime, type Runtime} from './runtime.js'

/** A view a story opens on: the renderer's, or the host's built-in table or text view. */
export type ViewKind = 'renderer' | 'table' | 'text'

/** Arguments every explorer and view story takes. */
export interface ScenarioArgs {
  /** A scenario key, `<renderer package>/<scenario id>`. */
  scenario: string
  /** Present the scenario with another renderer, or one that doesn't exist (`unavailable`). Default: the scenario's own. */
  renderer?: string
  initialMode?: ComparisonMode
  initialView?: ViewKind
  /** The scope: Changes (the default) or, with `false`, every item. */
  changesOnly?: boolean
  /** Mark a few presented items as an embedder would, for example with comment counts. */
  annotations?: boolean
  /** Render a consumer's content in the detail card (`renderDetails`). */
  details?: boolean
  /** Compare the scenario's After with itself: a comparison without changes. */
  unchanged?: boolean
}

/** Storybook `argTypes` for `ScenarioArgs`, offering `options` (default: every scenario) in the scenario select. */
export const scenarioArgTypes = (options: readonly Fixture[] = fixtures) =>
  ({
    scenario: {
      control: 'select',
      options: options.map(item => item.key),
      description: 'Renderer scenario (`<package>/<scenario id>` from scenarios.json)',
    },
    renderer: {control: 'select', options: [undefined, 'minimal', 'unavailable'], description: "Override the scenario's renderer"},
    initialMode: {
      control: 'inline-radio',
      options: ['animated', 'side-by-side', 'swipe', 'diff'],
      description:
        "Initial comparison mode; a renderer that doesn't support it opens in its default (diff when supported, else side by side)",
    },
    initialView: {control: 'inline-radio', options: ['renderer', 'table', 'text']},
    annotations: {control: 'boolean'},
    details: {control: 'boolean'},
  }) as const

/** The scenario, with its renderer overridden as the arguments ask. */
export function scenarioFixture(args: {scenario?: string | undefined; renderer?: string | undefined}): Fixture {
  if (!args.scenario) throw new Error('The story names no scenario')
  const item = fixture(args.scenario)
  if (!args.renderer) return item
  return {...item, renderer: args.renderer === 'unavailable' ? 'unavailable-renderer' : args.renderer}
}

/** A Storybook loader for stories that need only the shared runtime, not a scenario. */
export const runtimeLoader = async (): Promise<{runtime: Runtime}> => ({runtime: await loadRuntime()})

/** Loads the runtime and the scenario's computed view subject. */
export const preparedLoader = async ({args}: {args: Partial<ScenarioArgs>}): Promise<{runtime: Runtime; prepared: PreparedFixture}> => {
  const runtime = await loadRuntime()
  return {runtime, prepared: await prepareFixture(scenarioFixture(args), runtime, args.unchanged)}
}

/** Loaded data, as Storybook passes it to `render`. */
export interface Loaded {
  runtime: Runtime
  prepared?: PreparedFixture
}

/** One story per renderer package (name it in the story, where Storybook's indexer reads it): its first scenario, with the package's other scenarios offered. */
/** A renderer package's scenarios, optionally only those for one definition renderer name (one bundle can present several). */
export function rendererStory(name: string, renderer?: string) {
  const options = fixturesOf(name).filter(item => renderer === undefined || item.renderer === renderer)
  return {args: {scenario: options[0]!.key}, argTypes: scenarioArgTypes(options)}
}

/** Markers an embedder (such as a comment system) might put on a scenario's items: on entities, a property and a relationship. */
export function sampleAnnotations(item: Fixture): TargetAnnotation[] {
  const extraction: Extraction = item.after ?? item.extraction!
  // A single extraction presents its items as the after side.
  const side = 'after' as const
  const [first, second] = extraction.entities
  const property = extraction.entities.find(entity => entity.data && Object.keys(entity.data).length > 0)
  const relationship = extraction.relationships[0]
  return [
    ...(first ? [{target: {kind: 'entity' as const, id: first.id, side}, count: 2, tone: 'attention' as const}] : []),
    ...(second ? [{target: {kind: 'entity' as const, id: second.id, side}, count: 1}] : []),
    ...(property
      ? [{target: {kind: 'entity' as const, id: property.id, side, path: propertyPath(Object.keys(property.data!)[0]!)}, count: 1}]
      : []),
    ...(relationship
      ? [{target: {kind: 'relationship' as const, id: relationship.id, side}, label: 'Needs review', tone: 'done' as const}]
      : []),
  ]
}

/** A rule's result in `sampleVerification`. */
function sampleResult(
  rule: string,
  body: VerificationResult['body'],
  violations: VerificationResult['violations'],
  level: VerificationResult['level'] = 'required',
): VerificationResult {
  const unexcepted = violations.filter(violation => violation.exception === undefined).length
  const broken: VerificationResult['enforcement'] = level === 'advisory' ? 'warn' : 'fail'
  return {
    rule,
    description: `The ${rule} rule.`,
    body,
    level,
    outcome: violations.length ? 'violation' : 'pass',
    coverage: 'complete',
    selected: violations.length,
    violations,
    enforcement: unexcepted ? broken : 'pass',
    excepted: violations.length - unexcepted,
    unexcepted,
    staleExceptions: [],
    looseExceptions: [],
    movedExceptions: [],
    pointer: '/rules/0',
    takesExceptions: true,
  }
}

/**
 * A verification of the scenario's extraction (its After), as `projections enforce` would write one: a relationship
 * that breaks a rule, a cycle through two entities, an excepted violation, an advisory rule's violation and a rule
 * that couldn't judge it.
 */
export function sampleVerification(item: Fixture): Verification {
  const {entities, relationships}: Pick<Extraction, 'entities' | 'relationships'> = item.after ??
    item.extraction ?? {entities: [], relationships: []}
  const [first, second, third] = entities
  const relationship = relationships[0]
  const evidence = (ids: string[], relationshipIds: string[] = []) => ({entities: ids, relationships: relationshipIds})
  return {
    format: 'projections.verification',
    version: 0,
    projection: 'scenario',
    revision: null,
    extraction: {digest: null, inputs: {}, canonicalInputs: true, completenessDeclared: false},
    rules: {path: '.github/projections/scenario/rules.yaml', digest: 'sha256:0'},
    exceptions: {current: true, recordedWith: null, extractor: null},
    selectors: {},
    enforcement: 'fail',
    results: [
      ...(relationship
        ? [
            sampleResult('layers-depend-downward', 'never', [
              {
                from: relationship.from,
                to: relationship.to,
                message: `\`${relationship.from}\` depends on \`${relationship.to}\`, above it (layers-depend-downward).`,
                evidence: evidence([relationship.from, relationship.to], [relationship.id]),
              },
            ]),
          ]
        : []),
      ...(first && second
        ? [
            sampleResult('no-cycles', 'no-cycles', [
              {
                members: [first.id, second.id],
                message: `\`${first.id}\` and \`${second.id}\` depend on each other (no-cycles).`,
                evidence: evidence([first.id, second.id]),
              },
            ]),
          ]
        : []),
      ...(third
        ? [
            sampleResult('owned', 'must', [
              {
                entity: third.id,
                message: `\`${third.id}\` has no owner (owned).`,
                evidence: evidence([third.id]),
                exception: '/rules/2/exceptions/0',
                reason: 'Shared by every team.',
              },
            ]),
          ]
        : []),
      ...(second
        ? [
            sampleResult(
              'small-modules',
              'must',
              [{entity: second.id, message: `\`${second.id}\` is over its size budget (small-modules).`, evidence: evidence([second.id])}],
              'advisory',
            ),
          ]
        : []),
      {
        ...sampleResult('documented', 'must', []),
        outcome: 'inconclusive',
        coverage: 'partial',
        missing: ['data.docs'],
        enforcement: 'warn',
      },
    ],
  }
}

/** A consumer's details content: the selection's targets and where the renderer draws the selected item. */
export function DetailsSlot({selection, projection}: {selection: ProjectionSelection; projection: ProjectionController}): ReactNode {
  const anchor = useProjectionAnchor(projection)
  return (
    <div className="sb-slot">
      <p>
        <strong>Consumer slot</strong>
      </p>
      <p>
        Targets: <output aria-label="Slot targets">{selection.targets.map(encodeTarget).join(' ') || 'None'}</output>
      </p>
      <p>
        Anchor:{' '}
        <output aria-label="Selection anchor">
          {anchor
            ? `${anchor.side} ${Math.round(anchor.x)},${Math.round(anchor.y)} ${Math.round(anchor.width)}×${Math.round(anchor.height)}`
            : 'Not shown'}
        </output>
      </p>
    </div>
  )
}

/** `renderDetails` for the detail card when a story's `details` argument is on: the `DetailsSlot`. */
export const renderDetails = (selection: ProjectionSelection, projection: ProjectionController) => (
  <DetailsSlot selection={selection} projection={projection} />
)

/** The Storybook `globals.viewport` value for the phone viewport `.storybook/preview.tsx` declares. */
export const mobile = {viewport: {value: 'mobile', isRotated: false}}
