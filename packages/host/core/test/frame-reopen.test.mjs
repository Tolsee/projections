// A renderer frame that opens its renderer's document itself (frame/opened.ts) while its own document may still load
// or answer: only the frame's own document's loads count against it until the opened one is assigned, and a renderer
// that answers meanwhile keeps its document, its navigation check and its frame.
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {FrameLifecycle} from '../dist/frame/lifecycle.js'
import {OpenedDocument} from '../dist/frame/opened.js'
import {loadChecked} from '../dist/frame/checked.js'
import {pageRendererDocuments, setRendererDocuments} from '../dist/frame/documents.js'

const noop = () => undefined

/** A window whose timers never fire on their own. */
const view = {setTimeout: () => 1, clearTimeout: noop}

/** The renderer's URL the frames load. */
const rendererUrl = 'http://127.0.0.1:1/T/renderers/graph/index.html'

/** A frame showing `src`, whose `load` the test fires. */
class Frame extends EventTarget {
  src = rendererUrl
  style = {}
  dataset = {}
  getAttribute(name) {
    return name === 'src' ? this.src : null
  }
  hasAttribute(name) {
    return name === 'srcdoc' ? this.srcdoc !== undefined : this.getAttribute(name) !== null
  }
  load() {
    this.dispatchEvent(new Event('load'))
  }
}

/** A frame, its lifecycle, the events it reported, and an opener the test settles. */
function setup() {
  const iframe = new Frame()
  const events = []
  const lifecycle = new FrameLifecycle(view, iframe, 10_000, event => events.push(event), noop)
  let settle
  const opened = new OpenedDocument(
    () =>
      new Promise((resolve, reject) => {
        settle = {resolve, reject}
      }),
  )
  const open = () => opened.open(iframe, new URL(`${rendererUrl}#channel=c`), lifecycle)
  return {iframe, events, lifecycle, open, settle: () => settle}
}

const tick = () =>
  new Promise(resolve => {
    setTimeout(resolve)
  })

test("a load of the frame's own document while the opened one is fetched counts against it, not the opened one", async () => {
  const {iframe, lifecycle, open, settle} = setup()
  open()
  iframe.load()
  settle().resolve('blob:http://127.0.0.1:1/opened')
  await tick()
  assert.equal(iframe.src, 'blob:http://127.0.0.1:1/opened#channel=c')
  iframe.load()
  assert.equal(lifecycle.status, 'loading')
})

test('a renderer that answers while its document is reopened keeps its document and its navigation check', async () => {
  const {iframe, events, lifecycle, open, settle} = setup()
  iframe.load()
  open()
  assert.equal(lifecycle.ready(), true)
  settle().resolve('blob:http://127.0.0.1:1/opened')
  await tick()
  assert.equal(iframe.src, 'http://127.0.0.1:1/T/renderers/graph/index.html')
  iframe.load()
  assert.equal(lifecycle.status, 'failed')
  assert.match(events.at(-1).message, /navigated its frame/u)
})

test("a document that can't be opened doesn't stop a renderer that answered meanwhile", async () => {
  const {lifecycle, open, settle} = setup()
  open()
  lifecycle.ready()
  settle().reject(new Error('unavailable'))
  await tick()
  assert.equal(lifecycle.status, 'ready')
})

/** A frame that starts empty while the page checks its renderer's URL, and that check, which the test settles. */
function checked() {
  const frame = setup()
  frame.iframe.src = ''
  let decide
  const check = () =>
    new Promise((resolve, reject) => {
      decide = {resolve, reject}
    })
  const url = new URL('http://127.0.0.1:1/T/renderers/graph/index.html#channel=c')
  loadChecked(frame.iframe, url, frame.lifecycle, check, false)
  return {...frame, url, decide: () => decide}
}

test("a frame loads its renderer's URL once the page's check allows it, and fails when it refuses", async () => {
  const allowed = checked()
  assert.equal(allowed.iframe.src, '')
  allowed.decide().resolve(true)
  await tick()
  assert.equal(allowed.iframe.src, allowed.url.href)
  const refused = checked()
  refused.decide().resolve(false)
  await tick()
  assert.equal(refused.iframe.src, '')
  assert.equal(refused.lifecycle.status, 'failed')
  assert.match(refused.events.at(-1).message, /not loaded/u)
})

test('a check that settles after the fallback opened the document leaves the fallback alone', async () => {
  // Allowed late: the opened document stays, and its load counts as the frame's first.
  const late = checked()
  late.open()
  late.settle().resolve('blob:http://127.0.0.1:1/opened')
  await tick()
  late.decide().resolve(true)
  await tick()
  assert.equal(late.iframe.src, 'blob:http://127.0.0.1:1/opened#channel=c')
  late.iframe.load()
  assert.equal(late.lifecycle.status, 'loading')
  // Refused or failed late, while the fallback is still fetching: the frame isn't failed for it.
  for (const settleCheck of [decide => decide.resolve(false), decide => decide.reject(new Error('unreachable'))]) {
    const pending = checked()
    pending.open()
    settleCheck(pending.decide())
    await tick()
    assert.equal(pending.lifecycle.status, 'loading')
    pending.settle().resolve('blob:http://127.0.0.1:1/opened')
    await tick()
    assert.equal(pending.iframe.src, 'blob:http://127.0.0.1:1/opened#channel=c')
  }
})

test('a frame given a srcdoc document counts its loads, and later frames on the page start with that opener', async () => {
  const pageOpener = () => Promise.resolve({srcdoc: '<!doctype html><title>graph</title>'})
  setRendererDocuments(pageOpener)
  try {
    const iframe = new Frame()
    iframe.src = ''
    const lifecycle = new FrameLifecycle(view, iframe, 10_000, noop, noop)
    const opened = new OpenedDocument(undefined)
    assert.equal(opened.retries, true)
    // The frame's initial empty document doesn't count.
    iframe.load()
    opened.open(iframe, new URL(`${rendererUrl}#channel=c`), lifecycle)
    await tick()
    assert.match(iframe.srcdoc, /graph/u)
    iframe.load()
    assert.equal(lifecycle.ready(), true)
    opened.ready()
    assert.equal(pageRendererDocuments().first, true)
    iframe.load()
    assert.equal(lifecycle.status, 'failed')
  } finally {
    setRendererDocuments(undefined)
  }
})
