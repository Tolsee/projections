// A renderer pane's lifecycle as an explicit machine: loading until its frame is revealed, presenting while the browser
// draws it under the pane's status, then ready; failed for good when the host stops its renderer, until a new bundle
// loads. Each state keeps what the renderer has reported so far.
import {after, defineMachine, ignore} from '@githubnext/projections-machine'
import type {
  DrawnSize,
  RendererDetails,
  FrameSize,
  InitPayload,
  RendererCapabilities,
  RendererControl,
  RendererLegend,
  SummaryItem,
} from '@githubnext/projections-renderer-sdk/protocol'
import type {PaneState} from './pane.js'
import {paintsUndrawn} from './drawn-contract.js'
import {keptRendererErrors, revealPresentFallbackMs, revealPresentFrames} from './constants.js'

/** What a pane knows of its renderer, in every state. */
export type PaneReports = Omit<PaneState, 'status' | 'message'>

/** The pane's state: its frame's stage, and what its renderer reported. */
export type PaneLifecycleState =
  | {readonly kind: 'loading'; readonly reports: PaneReports}
  /**
   * The frame is revealed, under the pane's loading status: a browser doesn't render a frame while it's transparent, so
   * the frame is drawn only in the frames after it's shown, and the status covers it until then (`presented`).
   */
  | {readonly kind: 'presenting'; readonly reports: PaneReports}
  | {readonly kind: 'ready'; readonly reports: PaneReports}
  /** The host stopped the renderer (it timed out, navigated or flooded the host): final until a new bundle loads. */
  | {readonly kind: 'failed'; readonly reports: PaneReports; readonly message: string}

/** What a pane hears: its frame's reports, and the host giving it a new document or a new bundle. */
export type PaneLifecycleEvent =
  | {readonly type: 'ready'; readonly capabilities: RendererCapabilities}
  | {readonly type: 'revealed'}
  /**
   * The revealed frame has been shown for `revealPresentFrames` of the host's frames, the page is hidden, or
   * `revealPresentFallbackMs` has passed.
   */
  | {readonly type: 'presented'}
  | {readonly type: 'failed'; readonly message: string}
  /** The renderer acknowledged painting `progress` of the document `init`, at its frame's `size` when it says. */
  | {readonly type: 'rendered'; readonly progress: number; readonly init: InitPayload; readonly size?: FrameSize | undefined}
  /** The host laid the frame out at `size`. */
  | {readonly type: 'resized'; readonly size: FrameSize}
  | {readonly type: 'controls'; readonly controls: RendererControl[]}
  | {readonly type: 'steps'; readonly ends: number[]; readonly slots?: number | undefined}
  | {readonly type: 'aspect'; readonly ratio: number}
  | {readonly type: 'width'; readonly px: number}
  | {readonly type: 'height'; readonly px: number}
  | ({readonly type: 'legend'} & RendererLegend)
  | {readonly type: 'summary'; readonly items: SummaryItem[]}
  | {readonly type: 'scope'; readonly context: string[]}
  | ({readonly type: 'drawn'} & DrawnSize)
  | ({readonly type: 'details'} & RendererDetails)
  | {readonly type: 'error'; readonly message: string}
  | {readonly type: 'rejected'}
  /** The host sent the frame a new document: what was painted and stepped belongs to the old one. */
  | {readonly type: 'reinit'}
  /** The pane loads another bundle, starting over. */
  | {readonly type: 'reloaded'}

/** What a presenting pane keeps running: counting `count` of the host's frames, then sending `presented`. */
export interface PaneLifecycleActivity {
  readonly type: 'frames'
  readonly key: string
  readonly count: number
}

export const noReports: PaneReports = {steps: [], rendererErrors: [], rejected: 0, controls: []}

/** The state a pane starts in, and returns to when it loads another bundle. */
export const loadingLifecycle: PaneLifecycleState = {kind: 'loading', reports: noReports}

type Reporting = Exclude<PaneLifecycleState, {kind: 'failed'}>

/** Whether two frame sizes are the same size, or both unknown. */
const sameSize = (a: FrameSize | undefined, b: FrameSize | undefined) => a?.width === b?.width && a?.height === b?.height

/** Whether two reported values are equal: the renderer's reports arrive as new copies of plain data. */
function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null || Array.isArray(a) !== Array.isArray(b)) return false
  const keys = Object.keys(a)
  if (keys.length !== Object.keys(b).length) return false
  return keys.every(key => Object.hasOwn(b, key) && same((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key]))
}

/**
 * The same state with its reports changed, or the state itself when they don't. The painted init is compared by
 * identity: which document a pane painted, not what it contains.
 */
function reporting<S extends PaneLifecycleState>(state: S, reports: PaneReports): S {
  const before = state.reports
  const keys = Object.keys(reports) as (keyof PaneReports)[]
  const unchanged =
    keys.length === Object.keys(before).length &&
    keys.every(
      key => Object.hasOwn(before, key) && (key === 'renderedInit' ? before[key] === reports[key] : same(before[key], reports[key])),
    )
  return unchanged ? state : {...state, reports}
}

/** How a running renderer's reports change what the pane knows, in loading and ready alike. */
const reports = {
  ready: (state: Reporting, event: {capabilities: RendererCapabilities}) =>
    reporting(state, {...state.reports, capabilities: event.capabilities, controls: event.capabilities.controls ?? []}),
  rendered: (state: Reporting, event: {progress: number; init: InitPayload; size?: FrameSize | undefined}) => {
    const {renderedSize: _size, resizedSincePaint: _resized, ...rest} = state.reports
    return reporting(state, {
      ...rest,
      rendered: event.progress,
      renderedInit: event.init,
      ...(event.size ? {renderedSize: event.size} : {}),
      ...(paintsUndrawn(state.reports) ? {undrawn: true as const} : {}),
    })
  },
  resized: (state: Reporting, event: {size: FrameSize}) => {
    const {frameSize: was, renderedSize: painted} = state.reports
    // A resize away from the size last painted at outdates that paint, even if a later one returns to it: until the
    // renderer acknowledges a paint again, its frame may show what it drew in between.
    const outdated = painted !== undefined && !sameSize(event.size, was) && !sameSize(event.size, painted)
    return reporting(state, {...state.reports, frameSize: event.size, ...(outdated ? {resizedSincePaint: true as const} : {})})
  },
  controls: (state: Reporting, event: {controls: RendererControl[]}) => reporting(state, {...state.reports, controls: event.controls}),
  steps: (state: Reporting, event: {ends: number[]; slots?: number | undefined}) => {
    const {stepSlots: _slots, ...rest} = state.reports
    return reporting(state, {...rest, steps: event.ends, ...(event.slots === undefined ? {} : {stepSlots: event.slots})})
  },
  aspect: (state: Reporting, event: {ratio: number}) =>
    state.reports.aspect === event.ratio ? state : reporting(state, {...state.reports, aspect: event.ratio}),
  width: (state: Reporting, event: {px: number}) =>
    state.reports.width === event.px ? state : reporting(state, {...state.reports, width: event.px}),
  height: (state: Reporting, event: {px: number}) =>
    state.reports.height === event.px ? state : reporting(state, {...state.reports, height: event.px}),
  legend: (state: Reporting, event: {type: 'legend'} & RendererLegend) => {
    const {type: _type, ...legend} = event
    if (legend.items.length) return reporting(state, {...state.reports, legend})
    const {legend: _legend, ...rest} = state.reports
    return reporting(state, rest)
  },
  summary: (state: Reporting, event: {items: SummaryItem[]}) => {
    if (!event.items.length) {
      const {summary: _summary, ...rest} = state.reports
      return reporting(state, rest)
    }
    return JSON.stringify(state.reports.summary) === JSON.stringify(event.items)
      ? state
      : reporting(state, {...state.reports, summary: event.items})
  },
  scope: (state: Reporting, event: {context: string[]}) => {
    if (event.context.length) return reporting(state, {...state.reports, scopeContext: event.context})
    const {scopeContext: _context, ...rest} = state.reports
    return reporting(state, rest)
  },
  drawn: (state: Reporting, event: DrawnSize) => {
    const counts = {items: event.items, changes: event.changes}
    const drawn = event.focused === undefined ? counts : {...counts, focused: event.focused}
    return reporting(state, {...state.reports, drawn})
  },
  details: (state: Reporting, event: RendererDetails) =>
    reporting(state, {...state.reports, details: {id: event.id, sections: event.sections}}),
  error: (state: Reporting, event: {message: string}) =>
    reporting(state, {...state.reports, rendererErrors: [...state.reports.rendererErrors, event.message].slice(-keptRendererErrors)}),
  rejected: (state: Reporting) => reporting(state, {...state.reports, rejected: state.reports.rejected + 1}),
}

/**
 * A new document: the painted progress, the steps, what was drawn, whether it was said and the details belong to the old
 * one.
 */
const reinit = <S extends PaneLifecycleState>(state: S): S => {
  const {
    rendered: _rendered,
    renderedInit: _init,
    renderedSize: _size,
    resizedSincePaint: _resized,
    stepSlots: _slots,
    drawn: _drawn,
    undrawn: _undrawn,
    details: _details,
    ...rest
  } = state.reports
  return {...state, reports: {...rest, steps: []}}
}

const failed = (state: Reporting, event: {message: string}): PaneLifecycleState => ({
  kind: 'failed',
  reports: state.reports,
  message: event.message,
})

export const paneLifecycle = defineMachine<PaneLifecycleState, PaneLifecycleEvent, never, PaneLifecycleActivity>()({
  states: {
    loading: {
      on: {
        ...reports,
        revealed: state => ({kind: 'presenting', reports: state.reports}),
        presented: ignore,
        failed,
        reinit,
        reloaded: () => loadingLifecycle,
      },
    },
    presenting: {
      on: {
        ...reports,
        revealed: ignore,
        presented: state => ({kind: 'ready', reports: state.reports}),
        failed,
        reinit,
        reloaded: () => loadingLifecycle,
      },
      // The fallback ends the wait on a page that runs no frames, which presents nothing either.
      activities: () => [
        {type: 'frames', key: 'present', count: revealPresentFrames},
        after('present-fallback', revealPresentFallbackMs, {type: 'presented'}),
      ],
    },
    ready: {
      on: {
        ...reports,
        revealed: ignore,
        presented: ignore,
        failed,
        reinit,
        reloaded: () => loadingLifecycle,
      },
    },
    // A stopped frame reports nothing more; only a new bundle starts the pane over.
    failed: {
      on: {
        ready: ignore,
        revealed: ignore,
        presented: ignore,
        failed: ignore,
        rendered: ignore,
        resized: ignore,
        controls: ignore,
        steps: ignore,
        aspect: ignore,
        width: ignore,
        height: ignore,
        legend: ignore,
        summary: ignore,
        scope: ignore,
        drawn: ignore,
        details: ignore,
        error: ignore,
        rejected: ignore,
        reinit,
        reloaded: () => loadingLifecycle,
      },
    },
  },
})

/** The pane's state as `RendererPane` reports it (`PaneState`): its status, its failure's message and its reports. */
export function paneStateOf(state: PaneLifecycleState): PaneState {
  if (state.kind === 'failed') return {status: 'failed', message: state.message, ...state.reports}
  // Presenting, the pane still shows its loading status, over the frame the browser is drawing.
  return {status: state.kind === 'presenting' ? 'loading' : state.kind, ...state.reports}
}
