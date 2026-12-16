import {test} from 'node:test'
import assert from 'node:assert/strict'
import {explore} from '@githubnext/projections-machine/testing'
import {loadingLifecycle, paneLifecycle, paneStateOf} from '../dist/pane-lifecycle.js'
import {paneDiagnostics, undrawnDiagnostic} from '../dist/drawn-contract.js'

const first = {comparisonMode: 'animated'}
const capabilities = {protocolVersion: 1, controls: [{id: 'zoom', type: 'action', label: 'Zoom'}]}
const events = [
  {type: 'ready', capabilities},
  {type: 'revealed'},
  {type: 'presented'},
  {type: 'failed', message: 'timed out'},
  {type: 'rendered', progress: 1, init: first},
  {type: 'rendered', progress: 1, init: first, size: {width: 800, height: 600}},
  {type: 'resized', size: {width: 800, height: 600}},
  {type: 'resized', size: {width: 800, height: 300}},
  {type: 'controls', controls: []},
  {type: 'steps', ends: [0.5], slots: 3},
  {type: 'aspect', ratio: 2},
  {type: 'width', px: 640},
  {type: 'height', px: 300},
  {type: 'legend', items: [{label: 'Added', shape: 'swatch', token: 'color-added-muted'}]},
  {type: 'legend', items: []},
  {type: 'summary', items: [{kind: 'service'}]},
  {type: 'summary', items: []},
  {type: 'scope', context: ['web']},
  {type: 'scope', context: []},
  {type: 'drawn', items: 40, changes: 6},
  {type: 'details', id: 'a', sections: [{items: [{type: 'line', text: 'One'}]}]},
  {type: 'error', message: 'oops'},
  {type: 'rejected'},
  {type: 'reinit'},
  {type: 'reloaded'},
]

test('a pane is loading until revealed, presenting until its frame is drawn, fails for good, and starts over only with a new bundle', () => {
  explore(paneLifecycle, {
    from: loadingLifecycle,
    events,
    // Reports accumulate, so identity by stage and the reports' shape keeps the walk finite.
    key: state =>
      `${state.kind}|${Object.keys(state.reports).toSorted().join(',')}|${state.reports.rendererErrors.length}|${state.reports.rejected > 0}`,
    invariants: {
      'only a failed pane has a message': state => (state.kind === 'failed') === 'message' in state,
      'a pane keeps at most five errors': state => state.reports.rendererErrors.length <= 5,
      'a painted progress names its document': state =>
        (state.reports.rendered === undefined) === (state.reports.renderedInit === undefined),
      'a painted size belongs to a painted progress': state =>
        state.reports.renderedSize === undefined || state.reports.rendered !== undefined,
      'only a painted size can be outdated by a resize': state =>
        !state.reports.resizedSincePaint || state.reports.renderedSize !== undefined,
    },
    transitions: {
      'a failed pane leaves failed only for a new bundle': ({from, event, to}) =>
        from.kind !== 'failed' || to.kind === 'failed' || event.type === 'reloaded',
      'a revealed pane presents its frame before it is ready': ({from, event, to}) =>
        to.kind !== 'presenting' || from.kind === 'presenting' || (from.kind === 'loading' && event.type === 'revealed'),
      'a pane becomes ready only once its frame is presented': ({from, event, to}) =>
        to.kind !== 'ready' || from.kind === 'ready' || (from.kind === 'presenting' && event.type === 'presented'),
    },
    complete: true,
  })
})

test('a presenting pane still shows its loading status, while it counts frames or its fallback runs out', () => {
  const presenting = paneLifecycle.transition(loadingLifecycle, {type: 'revealed'}).state
  assert.equal(presenting.kind, 'presenting')
  assert.equal(paneStateOf(presenting).status, 'loading')
  assert.deepEqual(
    paneLifecycle.activities(presenting).map(activity => activity.type),
    ['frames', 'machine.after'],
  )
  assert.equal(paneStateOf(paneLifecycle.transition(presenting, {type: 'presented'}).state).status, 'ready')
})

test('the pane reports its status, failure and what its renderer said, as PaneState', () => {
  let state = loadingLifecycle
  const send = event => (state = paneLifecycle.transition(state, event).state)
  send({type: 'ready', capabilities})
  assert.deepEqual(paneStateOf(state).controls, capabilities.controls)
  assert.equal(paneStateOf(state).status, 'loading')
  send({type: 'rendered', progress: 0.5, init: first})
  send({type: 'revealed'})
  assert.equal(paneStateOf(state).status, 'loading')
  send({type: 'presented'})
  assert.equal(paneStateOf(state).status, 'ready')
  assert.equal(paneStateOf(state).rendered, 0.5)
  send({type: 'reinit'})
  assert.equal(paneStateOf(state).rendered, undefined)
  assert.equal(paneStateOf(state).renderedInit, undefined)
  const aspect = paneLifecycle.transition(state, {type: 'aspect', ratio: 2}).state
  assert.equal(paneLifecycle.transition(aspect, {type: 'aspect', ratio: 2}).state, aspect, 'the same report changes nothing')
  const width = paneLifecycle.transition(state, {type: 'width', px: 640}).state
  assert.equal(paneStateOf(width).width, 640)
  assert.equal(paneLifecycle.transition(width, {type: 'width', px: 640}).state, width, 'the same width changes nothing')
  send({type: 'failed', message: 'navigated'})
  assert.deepEqual([paneStateOf(state).status, paneStateOf(state).message], ['failed', 'navigated'])
  send({type: 'revealed'})
  assert.equal(paneStateOf(state).status, 'failed')
  send({type: 'reloaded'})
  assert.deepEqual(paneStateOf(state), {status: 'loading', steps: [], rendererErrors: [], rejected: 0, controls: []})
})

test('the pane keeps what its renderer says it draws for the document it has, and a new document clears it', () => {
  const send = (state, ...sent) => sent.reduce((current, event) => paneLifecycle.transition(current, event).state, state)
  const ready = send(loadingLifecycle, {type: 'ready', capabilities}, {type: 'revealed'}, {type: 'presented'})
  const drawn = send(ready, {type: 'drawn', items: 40, changes: 6})
  assert.deepEqual(paneStateOf(drawn).drawn, {items: 40, changes: 6})
  assert.equal(send(drawn, {type: 'drawn', items: 40, changes: 6}), drawn, 'the same size changes nothing')
  assert.deepEqual(paneStateOf(send(drawn, {type: 'drawn', items: 12, changes: 2})).drawn, {items: 12, changes: 2})
  assert.equal(paneStateOf(send(drawn, {type: 'reinit'})).drawn, undefined)
  // A stopped renderer's last word stays, but it says nothing more.
  const failed = send(drawn, {type: 'failed', message: 'navigated'})
  assert.deepEqual(paneStateOf(send(failed, {type: 'drawn', items: 1, changes: 1})).drawn, {items: 40, changes: 6})
})

test('a renderer that acknowledges a paint without saying what it draws breaks the contract, until the next document', () => {
  const send = (state, ...sent) => sent.reduce((current, event) => paneLifecycle.transition(current, event).state, state)
  const ready = send(loadingLifecycle, {type: 'ready', capabilities}, {type: 'revealed'}, {type: 'presented'})
  const said = send(ready, {type: 'drawn', items: 4, changes: 1}, {type: 'rendered', progress: 1, init: first})
  assert.equal(paneStateOf(said).undrawn, undefined)
  assert.deepEqual(paneDiagnostics(paneStateOf(said)), [])
  const silent = send(ready, {type: 'rendered', progress: 1, init: first})
  assert.equal(paneStateOf(silent).undrawn, true)
  assert.deepEqual(paneDiagnostics(paneStateOf(silent)), [undrawnDiagnostic])
  // Saying it after the paint doesn't undo the breach for that document; a new document starts clean, and saying it
  // before its paint keeps it clean.
  assert.equal(paneStateOf(send(silent, {type: 'drawn', items: 4, changes: 1})).undrawn, true)
  const next = send(silent, {type: 'reinit'})
  assert.equal(paneStateOf(next).undrawn, undefined)
  assert.equal(
    paneStateOf(send(next, {type: 'drawn', items: 2, changes: 0}, {type: 'rendered', progress: 1, init: {...first}})).undrawn,
    undefined,
  )
})

test("the pane keeps its renderer's last details, of whichever item, until a new document", () => {
  const send = (state, ...sent) => sent.reduce((current, event) => paneLifecycle.transition(current, event).state, state)
  const ready = send(loadingLifecycle, {type: 'ready', capabilities}, {type: 'revealed'}, {type: 'presented'})
  const sections = [{title: 'Covers', items: [{type: 'line', text: 'One', change: 'added'}]}]
  const described = send(ready, {type: 'details', id: 'a', sections})
  assert.deepEqual(paneStateOf(described).details, {id: 'a', sections})
  // Another item's replace them, none included.
  assert.deepEqual(paneStateOf(send(described, {type: 'details', id: 'b', sections: []})).details, {id: 'b', sections: []})
  assert.equal(paneStateOf(send(described, {type: 'reinit'})).details, undefined)
})

test('a report repeating what the pane knows, in a new copy, keeps its state', () => {
  const send = (state, ...sent) => sent.reduce((current, event) => paneLifecycle.transition(current, event).state, state)
  const ready = send(loadingLifecycle, {type: 'ready', capabilities}, {type: 'revealed'}, {type: 'presented'})
  const reported = send(
    ready,
    {type: 'rendered', progress: 1, init: first},
    {type: 'steps', ends: [0.5], slots: 3},
    {type: 'legend', items: [{label: 'Added', shape: 'swatch', token: 'color-added-muted'}]},
    {type: 'summary', items: []},
    {type: 'scope', context: ['web']},
  )
  const repeated = send(
    reported,
    {type: 'ready', capabilities: structuredClone(capabilities)},
    {type: 'rendered', progress: 1, init: first},
    {type: 'controls', controls: structuredClone(capabilities.controls)},
    {type: 'steps', ends: [0.5], slots: 3},
    {type: 'legend', items: [{label: 'Added', shape: 'swatch', token: 'color-added-muted'}]},
    {type: 'summary', items: []},
    {type: 'scope', context: ['web']},
  )
  assert.equal(repeated, reported)
  // The same progress painted for another document is news.
  assert.notEqual(send(reported, {type: 'rendered', progress: 1, init: {...first}}), reported)
})

test("the pane knows its frame's size and the size its renderer's last paint was made at, which a new document forgets", () => {
  const send = (state, ...sent) => sent.reduce((current, event) => paneLifecycle.transition(current, event).state, state)
  const small = {width: 800, height: 200}
  const grown = {width: 800, height: 4000}
  const painted = send(loadingLifecycle, {type: 'ready', capabilities}, {type: 'rendered', progress: 1, init: first, size: small})
  const resized = send(painted, {type: 'resized', size: grown})
  assert.deepEqual([paneStateOf(resized).renderedSize, paneStateOf(resized).frameSize], [small, grown])
  assert.deepEqual(paneStateOf(send(resized, {type: 'rendered', progress: 1, init: first, size: grown})).renderedSize, grown)
  // An acknowledgement that names no size says nothing of the size the last one named.
  assert.equal(paneStateOf(send(resized, {type: 'rendered', progress: 1, init: first})).renderedSize, undefined)
  assert.equal(paneStateOf(send(resized, {type: 'reinit'})).renderedSize, undefined)
  assert.deepEqual(paneStateOf(send(resized, {type: 'reinit'})).frameSize, grown)
})

test('a frame resized away from the size it was painted at and back is not painted at that size until acknowledged again', () => {
  const send = (state, ...sent) => sent.reduce((current, event) => paneLifecycle.transition(current, event).state, state)
  const tall = {width: 800, height: 4000}
  const short = {width: 800, height: 320}
  const painted = send(
    loadingLifecycle,
    {type: 'ready', capabilities},
    {type: 'resized', size: tall},
    {type: 'rendered', progress: 1, init: first, size: tall},
  )
  const back = send(painted, {type: 'resized', size: short}, {type: 'resized', size: tall})
  assert.equal(paneStateOf(back).resizedSincePaint, true)
  assert.equal(paneStateOf(send(back, {type: 'rendered', progress: 1, init: first, size: tall})).resizedSincePaint, undefined)
  // An acknowledgement that overtakes the host's notice of the resize it was painted at isn't outdated by that notice.
  const overtaken = send(painted, {type: 'rendered', progress: 1, init: first, size: short}, {type: 'resized', size: short})
  assert.equal(paneStateOf(overtaken).resizedSincePaint, undefined)
})
