import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {createElement} from 'react'
import {renderToStaticMarkup} from 'react-dom/server'
import {createNativeEngine} from '@githubnext/projections-engine/native'
import {comparisonModel, extractionModel, stepEmphasis} from '@githubnext/projections-renderer-kit'
import {compatibilityOf} from '../node_modules/.cache/test/compatibility.js'
import {
  attributeChanges,
  comparisonNames,
  comparisonRows,
  dataChanges,
  declarationNoun,
  limitEntries,
  qualifiedNames,
  readableId,
  revisionRows,
} from '../node_modules/.cache/test/model.js'
import {parameterBreaks, partsAt} from '../node_modules/.cache/test/parts.js'
import {Plain, Segments} from '../node_modules/.cache/test/runs.js'
import {signatureLayout, signatureSegments, signatureTokens} from '../node_modules/.cache/test/signature.js'
import {tokenize} from '../node_modules/.cache/test/tokenize.js'
import {objectMembers} from '../node_modules/.cache/test/object-members.js'
import {itemTexts} from '../node_modules/.cache/test/item-text.js'
import {fieldIsCode} from '../node_modules/.cache/test/data-changes-view.js'
import {ApiView} from '../node_modules/.cache/test/view.js'
import {declarationSections, rowSection} from '../node_modules/.cache/test/sections.js'
import {nameFit} from '../node_modules/.cache/test/name-fit.js'
import {DeclarationName} from '../node_modules/.cache/test/name-view.js'
import {packageName, packageNames} from '../node_modules/.cache/test/names.js'
import {routeMethod, sharedRoutePrefix, withoutRoutePrefix} from '../node_modules/.cache/test/routes.js'
import {Attributes} from '../node_modules/.cache/test/attributes-view.js'
import {plain} from '../../kit/test/markup.mjs'

const noop = () => undefined

const engine = createNativeEngine()
const api = entities => ({protocolVersion: 0, schema: 'api/v0', entities, relationships: []})
const declaration = (id, signature, kind = 'function') => ({id, kind, label: id, data: {signature}})

const before = api([
  declaration('greet', 'greet(): string'),
  declaration('parse', 'parse(text: string): Node'),
  declaration('legacy', 'legacy(): void'),
  declaration('stable', 'stable(): void'),
])
const after = api([
  declaration('greet', 'greet(name: string): string'),
  declaration('parse', 'tokenize(input: Buffer): Token[]'),
  declaration('added', 'added(): void'),
  declaration('stable', 'stable(): void'),
])
const fixture = name => JSON.parse(readFileSync(new URL(`../fixtures/${name}.json`, import.meta.url), 'utf8'))

async function comparison(a = before, b = after) {
  return comparisonModel(a, b, await engine.compare(a, b))
}

const props = (model, {comparing = true, diff = false, progress = 1, highlighting = 1} = {}) => ({
  init: {},
  model,
  comparing,
  diff,
  comparisonMode: diff ? 'diff' : comparing ? 'side-by-side' : undefined,
  progress,
  highlighting,
  direction: 1,
  schedule: [],
  rendererName: 'api',
  selectedId: null,
  hoveredId: null,
  emphasis: stepEmphasis([], progress, comparing ? highlighting : 0),
  onSelect: noop,
  onOpen: noop,
  reportSteps: noop,
  controls: {},
  declareControls: noop,
  onAction: () => noop,
  options: {},
  viewport: undefined,
  reducedMotion: false,
  locale: 'en',
})
const render = p => renderToStaticMarkup(createElement(ApiView, p))
/** Each row's markup, by data-entity-id. */
const footer = '<div class="pk-change-footer api-declaration-footer" data-change-footer="" data-projections-surface="band"></div>'
/** A row's footer status text: the word per part (icons carry no text), empty for an unchanged row. */
const statusOf = body =>
  plain(
    /<div class="pk-change-footer api-declaration-footer(?: api-classified-footer)?" data-change-footer="" data-projections-surface="band">(.*?)<\/div>/u.exec(
      body,
    )?.[1] ?? '',
  )
const rowsOf = markup =>
  Object.fromEntries(
    [...markup.matchAll(/<section [^>]*data-entity-id="([^"]+)"[^>]*>(.*?)<\/section>/gu)].map(([, id, body]) => [id, body]),
  )

test('segments merge two signatures, removals before the additions that replace them', () => {
  assert.deepEqual(signatureSegments('hello(): string', 'hello(name: string): string'), [
    {text: 'hello(', kind: 'same'},
    {text: 'name: string', kind: 'added'},
    {text: '): string', kind: 'same'},
  ])
  assert.deepEqual(signatureSegments('f(a: A): void', 'f(b: A): void'), [
    {text: 'f(', kind: 'same'},
    {text: 'a', kind: 'removed'},
    {text: 'b', kind: 'added'},
    {text: ': A): void', kind: 'same'},
  ])
  const segments = signatureSegments('f(a: A): void', 'f(b: A): void')
  assert.deepEqual(
    signatureTokens(segments, 'before')
      .map(token => token.text)
      .join(''),
    'f(a: A): void',
  )
  assert.deepEqual(
    signatureTokens(segments, 'after').filter(token => token.changed),
    [{text: 'b', changed: true}],
  )
  // Past the budget, even by members, the texts are one removal and one addition.
  const huge = signatureSegments('a '.repeat(1000), 'b '.repeat(1000))
  assert.deepEqual(huge, [
    {text: 'a '.repeat(1000).trimEnd(), kind: 'removed'},
    {text: 'b '.repeat(1000).trimEnd(), kind: 'added'},
    {text: ' ', kind: 'same'},
  ])
})

test('a value added to or removed from a long union marks that value, not the whole union', () => {
  const union = values => values.map(value => `"${value}"`).join(' | ')
  const values = Array.from({length: 600}, (_, index) => `VALUE_${index}`)
  // One value added: the rest is the same, however long.
  const added = signatureSegments(`status: ${union(values)}`, `status: ${union([...values.slice(0, 300), 'NEW', ...values.slice(300)])}`)
  assert.deepEqual(
    added.filter(segment => segment.kind !== 'same'),
    [{text: '| "NEW" ', kind: 'added'}],
  )
  // Changes far apart in a long union: compared value by value.
  const scattered = signatureSegments(
    union(values),
    union([...values.slice(0, 100), 'NEW', ...values.slice(100, 500), ...values.slice(501)]),
  )
  assert.deepEqual(
    scattered.filter(segment => segment.kind !== 'same'),
    [
      {text: '| "NEW" ', kind: 'added'},
      {text: '| "VALUE_500" ', kind: 'removed'},
    ],
  )
  assert.equal(signatureLayout(scattered), 'inline')
})

test('a signature of many overloads marks only the overload that changed, matched to its most alike', () => {
  // A method with 30 overloads, one of which gains a parameter: compared as one text it was one removal and one addition.
  const overloads = Array.from({length: 30}, (_, index) => `on(event: "event${index}", listener: (payload: Payload${index}) => void): this`)
  const many = overloads.join('; ')
  const changed = overloads.with(17, 'on(event: "event17", listener: (payload: Payload17) => void, options?: Options): this')
  const changedMany = changed.join('; ')
  const segments = signatureSegments(many, changedMany)
  assert.deepEqual(
    segments.filter(segment => segment.kind !== 'same'),
    [{text: ', options?: Options', kind: 'added'}],
  )
  assert.equal(signatureLayout(segments), 'inline')
  for (const [side, text] of [
    ['before', many],
    ['after', changedMany],
  ]) {
    assert.equal(
      signatureTokens(segments, side)
        .map(token => token.text)
        .join(''),
      text,
    )
  }
  // An overload inserted among alike ones is added whole; one removed is removed whole; neither touches the rest.
  const inserted = signatureSegments(many, overloads.toSpliced(5, 0, 'on(event: "extra", listener: () => void): this').join('; '))
  assert.deepEqual(
    inserted.filter(segment => segment.kind !== 'same'),
    [{text: '; on(event: "extra", listener: () => void): this', kind: 'added'}],
  )
  const removed = signatureSegments(many, overloads.toSpliced(29, 1).join('; '))
  assert.deepEqual(
    removed.filter(segment => segment.kind !== 'same'),
    [{text: `; ${overloads[29]}`, kind: 'removed'}],
  )
  // A comparison operator's overloads, one per line, are overloads too: its `<` opens no generic.
  const operators = ['<', '<=', '>', '>='].map(name => `static func ${name} (lhs: Version, rhs: Version) -> Bool`)
  assert.deepEqual(
    signatureSegments(operators.join('\n'), operators.with(2, 'static func > (lhs: Version, rhs: Build) -> Bool').join('\n')).filter(
      segment => segment.kind !== 'same',
    ),
    [
      {text: 'Version', kind: 'removed'},
      {text: 'Build', kind: 'added'},
    ],
  )
  // An overload too long to compare token by token is still the same when it is unchanged.
  const long = `f(${Array.from({length: 120}, (_, index) => `p${index}: string`).join(', ')}): void`
  assert.deepEqual(
    signatureSegments(`${long}; g(a: A): void`, `${long}; g(b: A): void`).filter(segment => segment.kind !== 'same'),
    [
      {text: 'a', kind: 'removed'},
      {text: 'b', kind: 'added'},
    ],
  )
  // An object type's members are not overloads.
  assert.deepEqual(
    signatureSegments('f(options: { a: string; b: number }): void', 'f(options: { a: string; c: number }): void').filter(
      segment => segment.kind !== 'same',
    ),
    [
      {text: 'b', kind: 'removed'},
      {text: 'c', kind: 'added'},
    ],
  )
})

test('a long type compared past the token budget marks only the member that changed', () => {
  const signature = side => fixture(`long-type-${side}`).entities.find(entity => entity.id === 'DeploymentConfig').data.signature
  const was = signature('before'),
    now = signature('after')
  assert.ok(was.length > 2500, 'the fixture is long enough to pass the token budget')
  const segments = signatureSegments(was, now)
  assert.deepEqual(
    segments.filter(segment => segment.kind !== 'same'),
    [{text: ' | "auto"', kind: 'added'}],
  )
  assert.equal(signatureLayout(segments), 'inline')
  // Changes far apart, in members at different depths: each is marked in place, the rest stays the same.
  const twice = now.replace('retentionDays: number', 'retentionDays?: number').replace('name: string; region', 'id: string; region')
  assert.deepEqual(
    signatureSegments(was, twice).filter(segment => segment.kind !== 'same'),
    [
      {text: 'name', kind: 'removed'},
      {text: 'id', kind: 'added'},
      {text: ' | "auto"', kind: 'added'},
      {text: '?', kind: 'added'},
    ],
  )
  // A member of 200,000 tokens, changed at its end, keeps its common start.
  const words = Array.from({length: 100_000}, (_, index) => `w${index}`).join(' ')
  assert.deepEqual(
    signatureSegments(`type Text = Words<${words}>`, `type Text = Words<${words} more>`).filter(segment => segment.kind !== 'same'),
    [{text: ' more', kind: 'added'}],
  )
  // A long union that loses one member.
  const union = Array.from({length: 400}, (_, index) => `"event-${index}"`)
  assert.deepEqual(
    signatureSegments(`type Event = ${union.join(' | ')}`, `type Event = ${union.toSpliced(200, 1).join(' | ')}`).filter(
      segment => segment.kind !== 'same',
    ),
    [{text: '| "event-200" ', kind: 'removed'}],
  )
})

/** Members of a string-literal union, as a schema's enum writes them. */
const literalUnion = values => values.map(value => `"${value}"`).join(' | ')
/** Rendered markup's text, its quotes unescaped. */
const quoted = markup => plain(markup).replaceAll('&quot;', '"')

test("a union's inline diff marks whole members: an inserted one whole, the unchanged ones around it not at all", () => {
  // Members that share their quotes and a prefix: aligned on those, the inserted ones borrowed `"trunk-` of the next.
  const was = ['trunk-2c8p', 'trunk-2c12p', 'trunk-4c1p', 'trunk-4c2p', 'trunk-4c8p', 'trunk-8c1p', 'trunk-8c4p']
  const now = [
    'trunk-2c8p',
    'trunk-2c12p',
    'trunk-3c8p',
    'trunk-3c12p',
    'trunk-4c1p',
    'trunk-4c2p',
    'trunk-4c8p',
    'trunk-4c12p',
    'trunk-8c1p',
    'trunk-8c4p',
  ]
  const segments = signatureSegments(`profile?: ${literalUnion(was)}`, `profile?: ${literalUnion(now)}`)
  assert.deepEqual(
    segments.filter(segment => segment.kind !== 'same'),
    [
      {text: '"trunk-3c8p" | "trunk-3c12p" | ', kind: 'added'},
      {text: '"trunk-4c12p" | ', kind: 'added'},
    ],
  )
  assert.equal(signatureLayout(segments), 'inline')
  // Drawn, each part an added run marks is a whole member or its separator, never part of one.
  const marked = [...renderToStaticMarkup(createElement(Segments, {segments})).matchAll(/<ins[^>]*>(.*?)<\/ins>/gu)].map(([, run]) =>
    quoted(run).trim(),
  )
  assert.deepEqual(marked, ['"trunk-3c8p"', '|', '"trunk-3c12p"', '|', '"trunk-4c12p"', '|'])
  // In an object type, where the union is one part, its spaces are drawn outside the marks, which end on the members.
  const nested = signatureSegments(`profile?: { value?: ${literalUnion(was)} }`, `profile?: { value?: ${literalUnion(now)} }`)
  assert.deepEqual(
    [...renderToStaticMarkup(createElement(Segments, {segments: nested})).matchAll(/<ins[^>]*>(.*?)<\/ins>/gu)].map(([, run]) =>
      quoted(run),
    ),
    ['"trunk-3c8p" | "trunk-3c12p" |', '"trunk-4c12p" |'],
  )
  // A literal changed in place is one member removed and another added, whole; an escaped quote stays in its literal.
  assert.deepEqual(
    signatureSegments('kind: "a\\"b" | "c"', 'kind: "a\\"d" | "c"').filter(segment => segment.kind !== 'same'),
    [
      {text: '"a\\"b"', kind: 'removed'},
      {text: '"a\\"d"', kind: 'added'},
    ],
  )
})

test('a string literal is one token, and a quote no quote closes is a character of its own', () => {
  assert.deepEqual(tokenize('a "x \\"y\\" z" | "w"'), ['a', ' ', '"x \\"y\\" z"', ' ', '|', ' ', '"w"'])
  // Unclosed on its line: the quote stands alone, and the next line's literal is still one token.
  assert.deepEqual(tokenize('f("a\n"b"'), ['f', '(', '"', 'a', '\n', '"b"'])
  // Every quote escaped, so none closes: each is read once, not again from each quote to the end of the line.
  const escaped = '\\"x\\"'.repeat(20_000)
  const tokens = tokenize(escaped)
  assert.equal(tokens.join(''), escaped)
  assert.equal(tokens.length, 5 * 20_000)
})

test("a union's member wraps between its words, never inside a code such as 4C8P", () => {
  const text = `profile?: { label?: ${literalUnion(['1C4P', '4C8P trunk', '1C4P:4C1P breakout'])} }`
  // Each break opportunity (`pk-wbr`) drawn as `¦`: none falls between two letters or digits.
  const breaks = quoted(renderToStaticMarkup(createElement(Plain, {text})).replaceAll('<span class="pk-wbr"></span>', '¦'))
  assert.equal(breaks.replaceAll('¦', ''), text)
  assert.doesNotMatch(breaks, /[\p{L}\p{N}]¦[\p{L}\p{N}]/u)
  assert.match(breaks, /"4C8P ¦trunk"/u)
})

test('a mostly surviving signature reads inline; a rewritten one splits into removed and added lines', () => {
  assert.equal(signatureLayout(signatureSegments('class Client', 'class Client implements AsyncDisposable')), 'inline')
  assert.equal(
    signatureLayout(signatureSegments('parse(source: string): Document', 'parse(source: string, options?: Options): Document')),
    'inline',
  )
  assert.equal(signatureLayout(signatureSegments('parse(text: string): Node', 'tokenize(input: Buffer): Token[]')), 'split')
  assert.equal(signatureLayout(signatureSegments('a '.repeat(1000), 'b '.repeat(1000))), 'split')
})

test('rows: each revision in its own ID order, and the diff lists every declaration once', async () => {
  const model = await comparison()
  const ids = rows => rows.map(row => row.id)
  assert.deepEqual(
    revisionRows(model, 'before').map(row => row.before.id),
    [...before.entities.map(e => e.id)].toSorted(),
  )
  assert.deepEqual(
    revisionRows(model, 'after').map(row => row.after.id),
    [...after.entities.map(e => e.id)].toSorted(),
  )
  assert.deepEqual(ids(comparisonRows(model)), ['added', 'greet', 'legacy', 'parse', 'stable'])
})

test('the diff renders every change with its status footer and signature diff, and unchanged rows plain', async () => {
  const model = await comparison()
  const rows = rowsOf(render(props(model, {diff: true})))
  assert.deepEqual(Object.keys(rows).toSorted(), ['added', 'greet', 'legacy', 'parse', 'stable'])
  assert.equal(statusOf(rows.added), 'Added')
  assert.match(
    rows.added,
    /class="api-signature pk-label added" data-change-hue="added" data-projections-changed-value="" data-projections-identifier=""><span class="api-line-mark pk-label" aria-hidden="true">\+<\/span><span class="pk-breakable"><span class="pk-token">added<span class="pk-wbr"><\/span>\(\):<\/span> <span class="pk-wbr"><\/span>void<\/span>/u,
  )
  assert.equal(statusOf(rows.legacy), 'Removed')
  assert.match(
    rows.legacy,
    /class="api-signature pk-label removed" data-change-hue="removed" data-projections-changed-value="" data-projections-identifier=""><span class="api-line-mark pk-label" aria-hidden="true">−<\/span><span class="pk-breakable"><span class="pk-token">legacy<span class="pk-wbr"><\/span>\(\):<\/span> <span class="pk-wbr"><\/span>void<\/span>/u,
  )
  assert.equal(statusOf(rows.greet), 'Modified')
  assert.match(
    rows.greet,
    /<pre class="api-signature pk-label" data-projections-identifier=""><span><span class="pk-breakable">greet<span class="pk-wbr"><\/span>\(<\/span><\/span><ins data-change-hue="added"><span class="pk-breakable">name: <span class="pk-wbr"><\/span>string<\/span><\/ins><span><span class="pk-breakable">\): <span class="pk-wbr"><\/span>string<\/span><\/span><\/pre>/u,
  )
  assert.match(rows.greet, /Signature changed from “greet\(\): string” to “greet\(name: string\): string”/u)
  // A rewritten signature splits into a removed line above an added one.
  const lines = [...rows.parse.matchAll(/<pre class="api-signature pk-label (removed|added)"[^>]*>(.*?)<\/pre>/gu)]
  assert.deepEqual(
    lines.map(([, hue, line]) => `${hue} ${plain(line)}`),
    ['removed −parse(text: string): Node', 'added +tokenize(input: Buffer): Token[]'],
  )
  assert.ok(!rows.stable.includes('pk-status') && !rows.stable.includes('<del') && !rows.stable.includes('<ins'))
  // The unchanged row still reserves its footer, so every row has the same rhythm.
  assert.ok(rows.stable.endsWith(footer))
  assert.match(
    rows.stable,
    /<pre class="api-signature pk-label" data-projections-identifier=""><span class="pk-breakable"><span class="pk-token">stable<span class="pk-wbr"><\/span>\(\):<\/span> <span class="pk-wbr"><\/span>void<\/span><\/pre>/u,
  )
})

test('a renamed declaration shows its previous label and its renamed signature', async () => {
  const model = await comparison(fixture('http-client-v1'), fixture('http-client-v2'))
  const rows = rowsOf(render(props(model, {diff: true})))
  assert.ok(!('fetchJson' in rows))
  assert.equal(statusOf(rows.getJson), 'RenamedModified')
  assert.match(
    rows.getJson,
    /Previously <\/span><span data-projections-identifier="" class="pk-identifier pk-truncate" title="fetchJson"><del>fetchJson<\/del><\/span>/u,
  )
  assert.match(
    rows.getJson,
    /<del data-change-hue="removed"><span class="pk-breakable">fetch<span class="pk-wbr"><\/span>Json<\/span><\/del><ins data-change-hue="added"><span class="pk-breakable">get<span class="pk-wbr"><\/span>Json<span class="pk-wbr"><\/span><\/span><\/ins>/u,
  )
  // Side-by-side, the before pane names it as the before revision did, under its row ID.
  assert.match(rowsOf(render(props(model, {progress: 0, highlighting: 0}))).getJson, />fetchJson<\/button>/u)
})

test('names, IDs and signatures are marked as code identifiers; status sits in the row footer, not beside the name', async () => {
  const model = await comparison(fixture('http-client-v1'), fixture('http-client-v2'))
  const rows = rowsOf(render(props(model, {diff: true})))
  assert.match(
    rows.getJson,
    /<span class="api-declaration-head">.*<button [^>]*class="entity-link pk-truncate" data-projections-identifier="" title="getJson"[^>]*>getJson<\/button><\/span>/u,
  )
  assert.match(
    rows.getJson,
    /<div class="pk-change-footer api-declaration-footer" data-change-footer="" data-projections-surface="band"><span class="pk-status-text"[^>]*><span class="pk-status-part renamed"/u,
  )
  assert.doesNotMatch(rows.getJson, /class="pk-status[^"]*" data-projections-identifier/u)
  assert.match(
    rows['ClientOptions.retries'],
    /data-projections-identifier="" title="ClientOptions.retries"[^>]*>ClientOptions.retries<\/button>/u,
  )
  for (const body of Object.values(rows)) {
    for (const pre of body.match(/<pre [^>]*>/gu)) assert.match(pre, /data-projections-identifier=""/u)
  }
  const nested = render(props(await comparison(member('headers'), member('header')), {diff: true}))
  assert.match(nested, /<code class="semantic-id" data-projections-identifier="">/u)
})

function member(name) {
  return {
    protocolVersion: 0,
    schema: 'api/v0',
    entities: [
      {...declaration('ts-api:(root):.:Response', 'interface Response', 'interface'), label: 'Response'},
      {...declaration(`ts-api%3A(root)%3A.%3AResponse:instance:${name}`, `"${name}": string`, 'member'), label: name},
    ],
    relationships: [
      {id: `contains:${name}`, kind: 'contains', from: 'ts-api:(root):.:Response', to: `ts-api%3A(root)%3A.%3AResponse:instance:${name}`},
    ],
  }
}

test('a nested declaration is named as code spells it, not by its encoded ID', async () => {
  const model = await comparison(member('headers'), member('headers'))
  const html = render(props(model, {diff: true}))
  assert.match(
    html,
    /<code class="semantic-id"[^>]*><span class="pk-breakable">Response\.<span class="pk-wbr"><\/span>headers<\/span><\/code>/u,
  )
  assert.doesNotMatch(plain(html), /%3A/u)
  // A top-level declaration's name is its label, so no second line repeats it.
  assert.equal(html.match(/class="semantic-id"/gu).length, 1)
})

test('a long list is compact: a nested declaration is named by its qualified name on one line', async () => {
  const schema = count => ({
    ...api([
      {...declaration('Pet', 'object', 'schema'), label: 'Pet'},
      ...Array.from({length: count}, (_, index) => ({
        ...declaration(`Pet field${index}`, `field${index}: string`, 'property'),
        label: `field${index}`,
      })),
    ]),
    relationships: Array.from({length: count}, (_, index) => ({id: `c${index}`, kind: 'contains', from: 'Pet', to: `Pet field${index}`})),
  })
  // Thirty rows are a short list: each nested name is its label, with its qualified name under it.
  const short = render(props(await comparison(schema(29), schema(29)), {diff: true}))
  assert.doesNotMatch(short, /data-density/u)
  assert.match(rowsOf(short)['Pet field3'], /title="field3"[^>]*>field3<\/button><\/span><code class="semantic-id"/u)
  // Past them, rows are compact, and a nested name is its qualified name alone.
  const long = render(props(await comparison(schema(30), schema(31)), {diff: true}))
  assert.match(long, /<div class="api-declarations" data-status-column="" data-density="compact">/u)
  // Unmeasured (drawn without layout), a compact name wraps, so what tells it apart is never hidden.
  assert.match(rowsOf(long)['Pet field3'], /class="entity-link api-compact-name"[^>]*title="Pet\.field3"[^>]*><span class="pk-breakable">/u)
  assert.doesNotMatch(long, /data-projections-cut/u)
  // What it shows is its accessible name; its whole name, its title, describes it.
  assert.doesNotMatch(rowsOf(long)['Pet field3'], /aria-label/u)
  assert.doesNotMatch(long, /class="semantic-id"/u)
  // An extraction's list is compact alike.
  assert.match(render(props(extractionModel(schema(31)), {comparing: false, highlighting: 0})), /data-density="compact"/u)
  // Each pane names a nested declaration by its own revision's names, so a renamed container reads as it was.
  const renamed = schema(31)
  renamed.entities[0] = {...renamed.entities[0], label: 'Animal'}
  const panes = await comparison(schema(31), renamed)
  assert.match(rowsOf(render(props(panes, {progress: 0})))['Pet field3'], /title="Pet\.field3"/u)
  assert.match(rowsOf(render(props(panes, {progress: 1})))['Pet field3'], /title="Animal\.field3"/u)
})

test('a label that spells its container path is not prefixed with it again', () => {
  const contains = (from, to) => ({id: `${from}>${to}`, kind: 'contains', from, to})
  const names = qualifiedNames({
    ...api([
      {...declaration('cli', 'specify'), label: 'specify'},
      {...declaration('bundle', 'specify bundle'), label: 'specify bundle'},
      {...declaration('add', 'specify bundle add'), label: 'specify bundle add'},
      {...declaration('Response', 'class Response'), label: 'Response'},
      {...declaration('headers', 'headers: Headers'), label: 'headers'},
      {...declaration('ResponseInit', 'type ResponseInit'), label: 'ResponseInit'},
      {...declaration('Wide', 'const Response\u{10400}'), label: 'Response\u{10400}'},
      {...declaration('Accent', 'const Response\u0301'), label: 'Response\u0301'},
    ]),
    relationships: [
      contains('cli', 'bundle'),
      contains('bundle', 'add'),
      contains('Response', 'headers'),
      contains('Response', 'ResponseInit'),
      contains('Response', 'Wide'),
      contains('Response', 'Accent'),
    ],
  })
  assert.equal(names.get('add'), 'specify bundle add')
  assert.equal(names.get('bundle'), 'specify bundle')
  assert.equal(names.get('headers'), 'Response.headers')
  assert.equal(names.get('ResponseInit'), 'Response.ResponseInit', 'a longer identifier is not a path')
  assert.equal(names.get('Wide'), 'Response.Response\u{10400}', 'nor is one continuing with a supplementary-plane letter')
  assert.equal(names.get('Accent'), 'Response.Response\u0301', 'or a combining mark')
})

test('qualified names fall back to the decoded ID where two declarations would share one', () => {
  const names = qualifiedNames(
    api([
      {...declaration('ts-api:(root):.:use', 'use(): void'), label: 'use'},
      {...declaration('ts-api:(root):.%2Fvanilla:use', 'use(): void'), label: 'use'},
    ]),
  )
  assert.deepEqual([...names.values()], ['ts-api:(root):.:use', 'ts-api:(root):./vanilla:use'])
  assert.equal(readableId('a%3Ab%3A%253Ac'), 'a:b::c')
})

test('a name a part spells that another declaration already has is told apart too', () => {
  const method = (id, label, ...types) => ({
    ...declaration(id, `${label}()`),
    label,
    data: {
      signature: `${label}()`,
      contract: {signatures: [{parameters: types.map((text, index) => ({name: `p${index}`, type: {text}})), returns: {text: 'void'}}]},
    },
  })
  // Two `use`s told apart by their parameters, one becoming `use(String)`, beside a declaration named `use(String)`.
  const names = qualifiedNames(
    api([
      method('use(A)', 'use', 'System.String'),
      method('use(B)', 'use', 'System.Int32'),
      {...declaration('literal', 'use'), label: 'use(String)'},
    ]),
  )
  const spelled = ['use(A)', 'use(B)', 'literal'].map(id => names.get(id))
  assert.equal(new Set(spelled).size, 3, spelled.join(' / '))
  assert.equal(names.get('use(B)'), 'use(Int32)')
  assert.equal(names.get('use(A)'), 'use(System.String)')
  assert.equal(names.get('literal'), 'use(String)')
})

test('declarations sharing a name are told apart by what differs: package, then parameters, then ID', () => {
  const contains = (from, to) => ({id: `${from}>${to}`, kind: 'contains', from, to})
  const method = (id, label, ...types) => ({
    ...declaration(id, `${label}()`),
    label,
    data: {
      signature: `${label}()`,
      contract: {signatures: [{parameters: types.map((text, index) => ({name: `p${index}`, type: {text}})), returns: {text: 'void'}}]},
    },
  })
  const names = qualifiedNames({
    ...api([
      {...declaration('Ext', 'class Ext'), label: 'Aspire.Hosting.Redis.RedisBuilderExtensions'},
      method(
        'M:Port(A)',
        'WithHostPort',
        'Aspire.Hosting.ApplicationModel.IResourceBuilder<Aspire.Hosting.Redis.RedisResource>',
        'System.Int32?',
      ),
      method(
        'M:Port(B)',
        'WithHostPort',
        'Aspire.Hosting.ApplicationModel.IResourceBuilder<Aspire.Hosting.Redis.RedisCommanderResource>',
        'System.Int32?',
      ),
      // The same short types: only their full names tell them apart.
      method('M:Wait(A)', 'Wait', 'One.Handle'),
      method('M:Wait(B)', 'Wait', 'Two.Handle'),
      // Literal types keep their dots, template literals too.
      method('M:Tag', 'Tag', '"a.b" | System.String'),
      method('M:On(A)', 'On', `\`api.\${string}\``),
      method('M:On(B)', 'On', `\`event.\${number}\``),
      {
        ...declaration('ts-api:@sveltejs/adapter-bun:.:AdapterOptions', 'interface AdapterOptions'),
        label: 'AdapterOptions',
        data: {signature: 'interface AdapterOptions', package: '@sveltejs/adapter-bun'},
      },
      {
        ...declaration('ts-api:@sveltejs/adapter-node:.:AdapterOptions', 'interface AdapterOptions'),
        label: 'AdapterOptions',
        data: {signature: 'interface AdapterOptions', package: '@sveltejs/adapter-node'},
      },
      {...declaration('bun:envPrefix', 'envPrefix?: string'), label: 'envPrefix'},
      {...declaration('node:envPrefix', 'envPrefix?: string'), label: 'envPrefix'},
    ]),
    relationships: ['M:Port(A)', 'M:Port(B)', 'M:Wait(A)', 'M:Wait(B)', 'M:Tag', 'M:On(A)', 'M:On(B)']
      .map(id => contains('Ext', id))
      .concat([
        contains('ts-api:@sveltejs/adapter-bun:.:AdapterOptions', 'bun:envPrefix'),
        contains('ts-api:@sveltejs/adapter-node:.:AdapterOptions', 'node:envPrefix'),
      ]),
  })
  assert.equal(
    names.get('M:Port(B)'),
    'Aspire.Hosting.Redis.RedisBuilderExtensions.WithHostPort(IResourceBuilder<RedisCommanderResource>, Int32?)',
  )
  assert.equal(names.get('M:Port(A)'), 'Aspire.Hosting.Redis.RedisBuilderExtensions.WithHostPort(IResourceBuilder<RedisResource>, Int32?)')
  assert.equal(names.get('M:Wait(A)'), 'Aspire.Hosting.Redis.RedisBuilderExtensions.Wait(One.Handle)')
  assert.equal(names.get('M:On(A)'), `Aspire.Hosting.Redis.RedisBuilderExtensions.On(\`api.\${string}\`)`)
  // A name no other declaration has gets nothing more.
  assert.equal(names.get('M:Tag'), 'Aspire.Hosting.Redis.RedisBuilderExtensions.Tag')
  // The package, from the declaration or its nearest container that records one, comes first.
  assert.equal(names.get('bun:envPrefix'), '@sveltejs/adapter-bun · AdapterOptions.envPrefix')
  assert.equal(names.get('ts-api:@sveltejs/adapter-node:.:AdapterOptions'), '@sveltejs/adapter-node · AdapterOptions')
})

test('declarations sharing a name in either revision are told apart in both', () => {
  const overload = (id, label, type) => ({
    ...declaration(id, `${label}()`),
    label,
    data: {signature: `${label}()`, contract: {signatures: [{parameters: [{name: 'p', type: {text: type}}], returns: {text: 'void'}}]}},
  })
  // Renamed in After, `a` no longer shares its name there, but still does in Before.
  const renamed = comparisonNames({
    before: api([overload('a', 'use', 'One.Handle'), overload('b', 'use', 'Two.Token')]),
    after: api([overload('a', 'renamed', 'One.Handle'), overload('b', 'use', 'Two.Token')]),
  })
  assert.deepEqual([renamed.before.get('a'), renamed.before.get('b')], ['use(Handle)', 'use(Token)'])
  assert.equal(renamed.after.get('a'), 'renamed(Handle)')
  // Short types that tell them apart in After but not in Before: both revisions get full types.
  const retyped = comparisonNames({
    before: api([overload('a', 'use', 'One.Handle'), overload('b', 'use', 'Two.Handle')]),
    after: api([overload('a', 'use', 'One.Handle'), overload('b', 'use', 'Two.Token')]),
  })
  assert.deepEqual([retyped.before.get('a'), retyped.before.get('b')], ['use(One.Handle)', 'use(Two.Handle)'])
  assert.deepEqual([retyped.after.get('a'), retyped.after.get('b')], ['use(One.Handle)', 'use(Two.Token)'])
  // A declaration whose ID changed is one declaration (its comparison row), told apart as one in both revisions.
  const a = overload('a', 'use', 'One.Handle')
  const moved = {...overload('a2', 'use', 'One.Handle')}
  const pairedModel = {
    before: api([a, overload('b', 'use', 'Two.Token')]),
    after: api([moved]),
    entities: [
      {id: 'a2', before: a, after: moved, status: 'unchanged'},
      {id: 'b', before: overload('b', 'use', 'Two.Token'), after: undefined, status: 'removed'},
    ],
  }
  const paired = comparisonNames(pairedModel)
  assert.equal(paired.before.get('a'), 'use(Handle)')
  assert.equal(paired.after.get('a2'), 'use(Handle)')
  // A part that tells some of them apart is kept, though they are still one group, and the next one finishes it.
  const pkg = (id, pkgName, type) => ({...overload(id, 'use', type), data: {...overload(id, 'use', type).data, package: pkgName}})
  const mixed = comparisonNames({
    before: api([pkg('a', 'p', 'Handle'), pkg('b', 'p', 'Token'), pkg('c', 'q', 'Handle')]),
    after: api([pkg('a', 'p', 'Handle'), pkg('b', 'q', 'Handle'), pkg('c', 'p', 'Token')]),
  })
  assert.deepEqual(
    ['a', 'b', 'c'].map(id => mixed.before.get(id)),
    ['p · use(Handle)', 'p · use(Token)', 'q · use(Handle)'],
  )
})

test('a compact name is cut only where wrapping would make a one-line row taller', () => {
  const line = 20
  const row = (signatureTop, signatureHeight) => ({name: {top: 100, line}, signature: {top: signatureTop, height: signatureHeight, line}})
  // Beside a one-line signature: cut.
  assert.equal(nameFit(row(100, 20)), 'cut')
  assert.equal(nameFit(row(102, 26)), 'cut')
  // Beside a signature of several lines, the row has room: wrap.
  assert.equal(nameFit(row(100, 80)), 'wrap')
  // A signature stacked under the name (a narrow frame): the row is already more than a line, so wrap.
  assert.equal(nameFit(row(124, 20)), 'wrap')
  // A compact name is the same markup wrapped or cut (the cut is a mark the list sets on it after measuring); a label is
  // cut at its end, and isn't a density cut.
  const name = qualified => renderToStaticMarkup(createElement(DeclarationName, {label: 'field3', qualified, select: {}, onClick: noop}))
  assert.match(name('Pet.field3'), /class="entity-link api-compact-name"[^>]*title="Pet\.field3"[^>]*><span class="pk-breakable">/u)
  assert.match(name(undefined), /class="entity-link pk-truncate"[^>]*title="field3"[^>]*>field3</u)
  assert.doesNotMatch(name(undefined), /data-projections-cut/u)
  // A route that leaves out its section's prefix shows less than its whole name: what it shows is its text, and so its
  // accessible name, which the cut (drawn by CSS at its start) leaves alone; the whole name is its title.
  const route = renderToStaticMarkup(
    createElement(DeclarationName, {
      label: 'GET (/locale/:locale)/notifications',
      qualified: 'GET (/locale/:locale)/notifications',
      shown: 'GET /notifications',
      select: {},
      onClick: noop,
    }),
  )
  assert.equal(plain(route), 'GET /notifications')
  // Every title is the whole name, the button's and a long segment's alike, so hovering any part of it says it.
  assert.deepEqual(
    [...new Set([...route.matchAll(/title="([^"]*)"/gu)].map(([, title]) => title))],
    ['GET (/locale/:locale)/notifications'],
  )
  assert.match(route, /class="pk-unbreakable"/u)
  assert.doesNotMatch(route, /aria-label/u)
  // A route's method is the kit's pill beside the button, which shows the rest: its text reads the same.
  const request = renderToStaticMarkup(
    createElement(DeclarationName, {
      label: 'GET (/locale/:locale)/notifications',
      qualified: 'GET (/locale/:locale)/notifications',
      shown: 'GET /notifications',
      method: 'GET',
      select: {},
      onClick: noop,
    }),
  )
  assert.equal(plain(request), 'GET /notifications')
  assert.match(
    request,
    /^<span class="api-route-name"><span class="api-route-method" id="[^"]+"><span class="pk-http-verb" data-method="GET">/u,
  )
  assert.match(request, /<button type="button" class="entity-link api-compact-name"[^>]*title="GET \(\/locale\/:locale\)\/notifications"/u)
  // The button is named by the pill and its path together, so its name is still what it shows: `GET /notifications`.
  const [, methodId] = /class="api-route-method" id="([^"]+)"/u.exec(request) ?? []
  const [, pathId, labelledBy] = /<button[^>]* id="([^"]+)" aria-labelledby="([^"]+)"/u.exec(request) ?? []
  assert.equal(labelledBy, `${methodId} ${pathId}`)
  const whole = renderToStaticMarkup(
    createElement(DeclarationName, {label: 'DELETE /pets/{id}', method: 'DELETE', select: {}, onClick: noop}),
  )
  assert.match(
    whole,
    /<button type="button" class="entity-link pk-truncate"[^>]*title="DELETE \/pets\/\{id\}"[^>]*>\/pets\/\{id\}<\/button>/u,
  )
  // A method its name doesn't start with draws no pill.
  assert.doesNotMatch(
    renderToStaticMarkup(createElement(DeclarationName, {label: 'pets', method: 'GET', select: {}, onClick: noop})),
    /pk-http-verb/u,
  )
})

test('a compact name is named from its package down, and cut at its start so its end stays', () => {
  const contains = (from, to) => ({id: `${from}>${to}`, kind: 'contains', from, to})
  const pkg = path => ({
    ...declaration(path, `package ${path}`, 'package'),
    label: path,
    data: {signature: `package ${path}`, contract: {declaration: 'package'}},
  })
  const extraction = {
    ...api([
      pkg('github.com/traefik/traefik/v3/pkg/config/dynamic'),
      {...declaration('RequestMirror', 'type RequestMirror struct'), label: 'RequestMirror'},
      {...declaration('DeepCopyInto', 'func (in *RequestMirror) DeepCopyInto(out *RequestMirror)'), label: 'DeepCopyInto'},
      {...declaration('Job', 'interface Job'), label: 'Job'},
      {...declaration('Job.run', 'run(): void'), label: 'run'},
    ]),
    relationships: [
      contains('github.com/traefik/traefik/v3/pkg/config/dynamic', 'RequestMirror'),
      contains('RequestMirror', 'DeepCopyInto'),
      contains('Job', 'Job.run'),
    ],
  }
  const full = comparisonNames({before: extraction, after: extraction})
  const relative = comparisonNames({before: extraction, after: extraction}, true)
  assert.equal(full.after.get('DeepCopyInto'), 'github.com/traefik/traefik/v3/pkg/config/dynamic.RequestMirror.DeepCopyInto')
  assert.equal(relative.after.get('DeepCopyInto'), 'dynamic.RequestMirror.DeepCopyInto')
  // The package row itself, and declarations in no package, are named as before.
  assert.equal(relative.after.get('github.com/traefik/traefik/v3/pkg/config/dynamic'), 'github.com/traefik/traefik/v3/pkg/config/dynamic')
  assert.equal(relative.after.get('Job.run'), 'Job.run')
  // A label already spelling its package's path is named from the package's own name too.
  const qualified = {
    ...api([
      pkg('example.com/project/dynamic'),
      {...declaration('Mirror', 'type RequestMirror struct'), label: 'example.com/project/dynamic.RequestMirror'},
      {...declaration('Mirror.DeepCopy', 'func DeepCopy()'), label: 'DeepCopy'},
    ]),
    relationships: [contains('example.com/project/dynamic', 'Mirror'), contains('Mirror', 'Mirror.DeepCopy')],
  }
  const spelled = comparisonNames({before: qualified, after: qualified}, true)
  assert.equal(spelled.after.get('Mirror'), 'dynamic.RequestMirror')
  assert.equal(spelled.after.get('Mirror.DeepCopy'), 'dynamic.RequestMirror.DeepCopy')
  assert.equal(packageName('github.com/traefik/traefik/v3'), 'traefik')
  assert.equal(packageName('throttle'), 'throttle')
  // Packages of the same own name are written by as much of their paths as tells them apart, so their declarations'
  // names don't read the same.
  const twins = {
    ...api([
      pkg('example.com/client/dynamic'),
      pkg('example.com/server/dynamic'),
      {...declaration('client.New', 'func New()'), label: 'New'},
      {...declaration('server.New', 'func New()'), label: 'New'},
    ]),
    relationships: [contains('example.com/client/dynamic', 'client.New'), contains('example.com/server/dynamic', 'server.New')],
  }
  const apart = comparisonNames({before: twins, after: twins}, true)
  assert.equal(apart.after.get('client.New'), 'client/dynamic.New')
  assert.equal(apart.after.get('server.New'), 'server/dynamic.New')
  assert.deepEqual(
    packageNames(['github.com/a/x/v2', 'github.com/b/x/v3', 'github.com/c/y']),
    new Map([
      ['github.com/a/x/v2', 'a/x'],
      ['github.com/b/x/v3', 'b/x'],
      ['github.com/c/y', 'y'],
    ]),
  )
})

test('a path prefix every route shares is shown once, on whole segments', () => {
  const route = label => ({...declaration(label, label, 'route'), label})
  const forem = [route('GET (/locale/:locale)/articles'), route('POST (/locale/:locale)/articles'), route('GET (/locale/:locale)')]
  assert.equal(sharedRoutePrefix(forem), '(/locale/:locale)')
  assert.equal(withoutRoutePrefix('GET (/locale/:locale)/articles', '(/locale/:locale)'), 'GET /articles')
  assert.equal(withoutRoutePrefix('GET (/locale/:locale)', '(/locale/:locale)'), 'GET /')
  // Never part of a segment, and never when a route isn't a verb and a path, or one route doesn't share it.
  assert.equal(sharedRoutePrefix([route('GET /users'), route('GET /user_sessions')]), undefined)
  assert.equal(sharedRoutePrefix([route('GET /admin/a'), {...route('x'), label: 'scope admin'}]), undefined)
  assert.equal(sharedRoutePrefix([route('GET /admin/a'), route('GET /b')]), undefined)
  assert.equal(withoutRoutePrefix('GET /b', '/admin'), 'GET /b')
  // Never inside an optional group, and a route is the prefix alone only when it is one optional group.
  assert.equal(sharedRoutePrefix([route('GET (/locale/:locale)/articles'), route('GET (/locale/:region)/comments')]), undefined)
  assert.equal(
    sharedRoutePrefix([route('GET (/locale/:locale)/admin(/:version)'), route('GET (/locale/:locale)/admin(/:version)/users')]),
    '(/locale/:locale)',
  )
  // A required prefix that is a route's whole path is that route, not a prefix: `GET /pets` would read `GET /`.
  assert.equal(sharedRoutePrefix([route('GET /pets'), route('GET /pets/{petId}')]), undefined)
  assert.equal(sharedRoutePrefix([route('GET /pets/{petId}'), route('GET /pets/{petId}/photo')]), '/pets')
})

test("a route's name leads with its method, an operation's property's too; a name that isn't a request has none", () => {
  assert.equal(routeMethod('DELETE (/locale/:locale)/articles/:id'), 'DELETE')
  assert.equal(routeMethod('POST /pets/{petId}/photo.caption'), 'POST')
  assert.equal(routeMethod('POST|PUT /webhooks/:provider'), 'POST|PUT')
  assert.equal(routeMethod('ANY /dev/mailbox'), 'ANY')
  assert.equal(routeMethod('scope admin'), undefined)
  assert.equal(routeMethod('/dev/mailbox'), undefined)
})

test("a route prefix is the shown revision's, so an unchanged route reads the same whatever the other removes", async () => {
  const route = label => ({...declaration(label, label, 'route'), label})
  const kept = Array.from({length: 32}, (_, index) => route(`GET /api/resource${index}`))
  // `/resource0`, removed, would read as `/api/resource0` does without the prefix.
  const withLegacy = api([...kept, route('GET /legacy'), route('GET /resource0')])
  const withoutLegacy = api(kept)
  const diff = rowsOf(render(props(await comparison(withLegacy, withoutLegacy), {diff: true})))
  const same = rowsOf(render(props(await comparison(withoutLegacy, withoutLegacy), {diff: true})))
  // After shares `/api`: an unchanged route leaves it out, as an unchanged comparison draws it.
  assert.match(plain(diff['GET /api/resource0']), /^GET \/resource0/u)
  assert.equal(diff['GET /api/resource0'], same['GET /api/resource0'])
  // A removed route outside it keeps its whole path and says so, so it doesn't read as one under it.
  assert.match(plain(diff['GET /legacy']), /^GET \/legacy \(not under \/api\)/u)
  assert.match(plain(diff['GET /resource0']), /^GET \/resource0 \(not under \/api\)/u)
  assert.match(plain(diff['GET /api/resource0']), /^GET \/resource0(?! \(not)/u)
  // The Before pane's routes share nothing, so each keeps its whole path.
  assert.match(
    plain(rowsOf(render(props(await comparison(withLegacy, withoutLegacy), {progress: 0})))['GET /api/resource0']),
    /^GET \/api\/resource0/u,
  )
})

test('an unchanged row in the diff is drawn exactly as an unchanged comparison draws it', async () => {
  const same = await comparison(after, after)
  const model = await comparison()
  assert.equal(rowsOf(render(props(model, {diff: true}))).stable, rowsOf(render(props(same, {diff: true}))).stable)
})

test('without highlighting the diff keeps its content and footers and drops only the emphasis and status words', async () => {
  const model = await comparison()
  const on = render(props(model, {diff: true}))
  const off = render(props(model, {diff: true, highlighting: 0}))
  assert.match(on, /data-highlighting="on"/u)
  assert.doesNotMatch(off, /pk-status-text/u)
  assert.equal(
    off,
    on
      .replace('data-highlighting="on"', 'data-highlighting="off"')
      .replaceAll(/<span class="pk-status-text".*?<\/span><\/span><\/div>/gu, '</div>'),
  )
})

test("side-by-side panes list each revision; with highlighting each marks its side's changes in their hue", async () => {
  const model = await comparison()
  const alone = extraction => render(props(extractionModel(extraction), {comparing: false, highlighting: 0}))
  const pane = (progress, highlighting) => render(props(model, {progress, highlighting}))
  // Without highlighting, each pane is its revision alone (selection IDs aside), its rows reserving empty status cells
  // in a column of one width.
  const reserved = markup =>
    markup.replaceAll(footer, '').replace(' style="--pk-status-width:11ch"', '').replace(' data-status-column=""', '')
  assert.equal(reserved(pane(0, 0)), alone(before))
  assert.equal(reserved(pane(1, 0)), alone(after))
  assert.equal(pane(0, 0).split(footer).length - 1, before.entities.length)
  const start = rowsOf(pane(0, 1)),
    end = rowsOf(pane(1, 1))
  assert.ok(!('added' in start) && !('legacy' in end))
  assert.equal(statusOf(start.legacy), 'Removed')
  assert.equal(statusOf(end.added), 'Added')
  assert.match(start.legacy, /class="api-signature pk-label removed"/u)
  assert.match(end.added, /class="api-signature pk-label added"/u)
  // A changed signature is in the modified hue in both panes, with no sign: each its side's own, marking what it adds.
  assert.match(
    start.greet,
    /class="api-signature pk-label modified" data-change-hue="modified" data-projections-identifier=""><span><span class="pk-breakable">greet<span class="pk-wbr"><\/span>\(<\/span><\/span><span><span class="pk-breakable">\): <span class="pk-wbr"><\/span>string<\/span><\/span>/u,
  )
  assert.match(
    end.greet,
    /class="api-signature pk-label modified" data-change-hue="modified" data-projections-identifier="">.*<mark><span class="pk-breakable">name: <span class="pk-wbr"><\/span>string<\/span><\/mark>/u,
  )
  assert.ok(![start.greet, end.greet, start.legacy, end.added].some(row => row.includes('api-line-mark')), 'a pane draws no sign')
  assert.ok(!start.parse.includes('<mark'), 'a rewrite is not marked run by run')
  assert.ok(!start.stable.includes('pk-status') && !end.stable.includes('<mark'))
})

test('text is never inserted as HTML', async () => {
  const hostile = api([declaration('x', 'x(): <script>a</script>')])
  const changed = api([declaration('x', 'x(y: number): <script>b</script>')])
  const markup = render(props(await comparison(hostile, changed), {diff: true}))
  assert.ok(markup.includes('&lt;script&gt;'))
  assert.ok(!markup.includes('<script>'))
})

test('more than 500 declarations show a notice', () => {
  const many = api(Array.from({length: 520}, (_, index) => declaration(`d${String(index).padStart(3, '0')}`, `d${index}(): void`)))
  const markup = render(props(extractionModel(many), {comparing: false, highlighting: 0}))
  assert.match(markup, /Showing 500 of 520 declarations/u)
  assert.equal(markup.match(/data-entity-id=/gu).length, 500)
})

/** The default comparison classified as the api-compatibility comparator would. */
const compatibility = {
  version: 0,
  ecosystem: 'typescript',
  rules: 'Test rules',
  counts: {breaking: 2, additive: 2, compatible: 0, unknown: 0},
  changes: {
    legacy: {level: 'breaking', reason: '`legacy` was removed', findings: []},
    parse: {level: 'breaking', kinds: ['binary', 'source'], reason: 'Parameter `text` no longer accepts `string`', findings: []},
    added: {level: 'additive', reason: '`added` was added', findings: []},
    greet: {level: 'additive', reason: 'Optional parameter `name` was added', findings: []},
  },
  notices: ['One revision lacks `data.contract`.'],
}
async function classified(options = {}, metadata = {compatibility}) {
  const model = await comparison()
  return {...props(model, options), init: {mode: 'comparison', comparison: {metadata}}}
}
const compatibilityOfRow = body => plain(/<span class="api-compatibility [a-z]+"[^>]*>(.*?)<\/span><\/div>/u.exec(body)?.[1] ?? '')

test('a classified diff keeps its notices, lists breaking changes first and states each level with its reason', async () => {
  const markup = render(await classified({diff: true}))
  // The host's summary bar counts the levels (see summary.test.mjs); the view draws no summary line of its own.
  assert.doesNotMatch(markup, /api-compatibility-counts|2 breaking|Test rules/u)
  assert.match(
    markup,
    /^<div class="api-view pk-stage"[^>]*><div class="api-panel pk-frame"><div class="api-compatibility-notices" data-projections-content="">/u,
  )
  const rows = rowsOf(markup)
  assert.deepEqual(Object.keys(rows), ['legacy', 'parse', 'added', 'greet', 'stable'])
  assert.equal(compatibilityOfRow(rows.legacy), 'Breaking')
  // Titles and assistive text take plain text: the code markers are dropped.
  assert.match(rows.legacy, /data-compatibility="breaking"[^>]*title="legacy was removed"/u)
  // The rules name and notices are prose with inline code too.
  assert.match(
    markup,
    /<p class="api-compatibility-notice">One revision lacks <code class="pk-code" data-projections-identifier=""><span class="pk-breakable">data.<span class="pk-wbr"><\/span>contract<\/span><\/code>.<\/p>/u,
  )
  assert.ok(!markup.includes('`'), 'no code marker is ever shown')
  assert.equal(compatibilityOfRow(rows.added), 'Additive')
  assert.match(
    rows.parse,
    /<p class="api-compatibility-reason" data-compatibility="breaking" style="visibility:visible;opacity:1" aria-hidden="false">Binary and source: Parameter <code class="pk-code" data-projections-identifier=""><span class="pk-breakable">text<\/span><\/code> no longer accepts <code class="pk-code" data-projections-identifier=""><span class="pk-breakable">string<\/span><\/code><\/p>/u,
  )
  // Change status keeps its own fixed cell before the compatibility.
  assert.match(
    rows.legacy,
    /<div class="pk-change-footer api-declaration-footer api-classified-footer" data-change-footer="" data-projections-surface="band"><span class="pk-status-text"/u,
  )
  assert.ok(!rows.stable.includes('api-compatibility'))
  // An unchanged row's footer is exactly the kit's empty footer.
  assert.ok(rows.stable.endsWith(footer))
})

test('without highlighting a classified diff keeps every reserved line and drops the levels', async () => {
  const off = rowsOf(render(await classified({diff: true, highlighting: 0})))
  assert.equal(compatibilityOfRow(off.legacy), '')
  assert.match(
    off.legacy,
    /<p class="api-compatibility-reason" data-compatibility="breaking" style="visibility:hidden;opacity:0" aria-hidden="true">/u,
  )
})

test('breaking only lists the breaking changes, in both modes', async () => {
  const options = {diff: true, controls: {breakingOnly: true}}
  const diff = rowsOf(render({...(await classified({diff: true})), controls: {breakingOnly: true}}))
  assert.deepEqual(Object.keys(diff), ['legacy', 'parse'])
  const pane = rowsOf(render({...(await classified({progress: 0})), controls: {breakingOnly: true}}))
  assert.deepEqual(Object.keys(pane), ['legacy', 'parse'])
  const none = render({
    ...(await classified({diff: true}, {compatibility: {...compatibility, changes: {added: compatibility.changes.added}}})),
    controls: options.controls,
  })
  assert.match(none, /No breaking changes/u)
})

test('side by side, the level reads its reason to assistive technology instead of a reason line', async () => {
  const rows = rowsOf(render(await classified({progress: 0})))
  assert.match(
    rows.legacy,
    /data-icon="breaking" aria-hidden="true"><\/span><span class="pk-label">Breaking<\/span><span class="sr-only">: legacy was removed<\/span>/u,
  )
  assert.ok(!rows.legacy.includes('api-compatibility-reason'))
  // At the endpoint without highlighting, nothing is stated.
  assert.ok(!rowsOf(render(await classified({progress: 0, highlighting: 0}))).legacy.includes('api-compatibility '))
})

test('a classification that is missing or malformed is ignored', () => {
  assert.equal(compatibilityOf(undefined), undefined)
  assert.equal(compatibilityOf({compatibility: {version: 1, changes: {}}}), undefined)
  const parsed = compatibilityOf({
    compatibility: {version: 0, changes: {a: {level: 'fatal', reason: 'x'}, b: {level: 'breaking', reason: 'y', kinds: [1, 'source']}}},
  })
  assert.deepEqual([...parsed.changes], [['b', {level: 'breaking', kinds: ['source'], reason: 'y'}]])
  assert.equal(parsed.counts.breaking, 1)
})

test('past the limit every change is drawn, however many, and only unchanged declarations are left out', async () => {
  // A shared response renamed under 520 operations, three schemas added (IDs that sort after every operation) and ten
  // unchanged ones after them.
  const operations = response =>
    Array.from({length: 520}, (_, index) =>
      declaration(`operation:op${String(index).padStart(3, '0')}`, `op${index}() → 404: ${response}`, 'operation'),
    )
  const schemas = ['A', 'B', 'C'].map(name => declaration(`schema:${name}`, 'object', 'schema'))
  const unchanged = Array.from({length: 10}, (_, index) => declaration(`type:T${index}`, 'object', 'schema'))
  const model = await comparison(api([...operations('Error'), ...unchanged]), api([...operations('NotFound'), ...schemas, ...unchanged]))
  for (const options of [{diff: true}, {progress: 1}]) {
    const markup = render(props(model, options))
    const ids = Object.keys(rowsOf(markup))
    assert.equal(ids.length, 523)
    assert.deepEqual(ids.slice(-3), ['schema:A', 'schema:B', 'schema:C'], 'the added schemas are drawn, in ID order')
    assert.match(markup, /Showing 523 of 533 declarations/u)
  }
  // Under the Changes scope too.
  const ids = model.entities.filter(row => row.status !== 'unchanged').map(row => row.id)
  const scope = {changes: new Set(ids), context: new Set(), shown: new Set(ids)}
  const scoped = Object.keys(rowsOf(render({...props(model, {diff: true}), scope})))
  assert.equal(scoped.length, 523)
  assert.ok(scoped.includes('schema:C'))
})

test('declarations are drawn in sections by the kind of their outermost container, each led by its subject', async () => {
  const contains = (from, to) => ({id: `contains:${from}:${to}`, kind: 'contains', from, to})
  const document = (operations, extra = []) => ({
    ...api([
      declaration('security:key', 'apiKey in header', 'security-scheme'),
      declaration('schema:Pet', 'object', 'schema'),
      declaration('property:Pet.name', 'name: string', 'property'),
      ...operations.map(([id, signature]) => declaration(id, signature, 'operation')),
      ...extra,
    ]),
    relationships: [contains('schema:Pet', 'property:Pet.name')],
  })
  const operations = ['a', 'b', 'c', 'd'].map(name => [`operation:${name}`, `${name}()`])
  const model = await comparison(
    document(operations),
    document(
      operations.map(([id, signature]) => [id, id === 'operation:a' ? `${signature} → 404` : signature]),
      [declaration('schema:Tag', 'object', 'schema')],
    ),
  )
  const sections = markup =>
    [
      ...markup.matchAll(
        /<section class="pk-group[^"]*api-section"[^>]*>.*?data-icon="([a-z]+)".*?<span class="pk-group-label[^"]*"[^>]*><span class="pk-breakable">(.*?)<\/span><\/span><span class="pk-group-meta pk-label"[^>]*>([^<]+)<\/span>/gu,
      ),
    ].map(([, icon, title, meta]) => `${icon} ${plain(title)} ${meta}`)
  const markup = render(props(model, {diff: true}))
  // Routes first, then the other declarations (an OpenAPI document's components), then its security schemes.
  assert.deepEqual(sections(markup), ['route Routes 4', 'symbol Components 3', 'credential Security schemes 1'])
  assert.deepEqual(Object.keys(rowsOf(markup)), [
    'operation:a',
    'operation:b',
    'operation:c',
    'operation:d',
    'property:Pet.name',
    'schema:Pet',
    'schema:Tag',
    'security:key',
  ])
  // Under the Changes scope, a run of unchanged declarations folds within its section, never across two.
  const changed = new Set(['operation:a', 'schema:Tag'])
  const scoped = render({...props(model, {diff: true}), scope: {changes: changed, context: new Set(), shown: changed}})
  assert.deepEqual(
    [...scoped.matchAll(/class="pk-fold-label[^"]*"[^>]*>([^<]+)</gu)].map(([, label]) => label),
    ['3 unchanged declarations', '2 unchanged declarations'],
  )
})

test("a section's header counts the declarations it lists: both revisions' in the diff, its own in a pane", async () => {
  // The default comparison removes `legacy` and adds `added`: four declarations a side, five in the diff.
  const model = await comparison()
  const count = markup => /<span class="pk-group-meta pk-label"[^>]*>([^<]+)<\/span>/u.exec(markup)?.[1]
  const rows = markup => Object.keys(rowsOf(markup)).length
  const diff = render(props(model, {diff: true}))
  assert.equal(count(diff), '5')
  assert.equal(rows(diff), 5)
  for (const progress of [0, 1]) {
    const pane = render(props(model, {progress}))
    assert.equal(count(pane), '4')
    assert.equal(rows(pane), 4)
  }
})

test("past the limit a section's header reads how many it lists of how many it holds, and names them for the check", () => {
  const markup = render(props(extractionModel(fixture('large-surface')), {comparing: false, highlighting: 0}))
  assert.match(markup, /data-projections-count="500" data-projections-count-total="600"/u)
  assert.match(markup, /<span class="pk-group-meta pk-label" data-projections-count-label="">500 of 600<\/span>/u)
  const source = JSON.parse(/data-projections-count-source="([^"]*)"/u.exec(markup)?.[1].replaceAll('&quot;', '"') ?? '[]')
  assert.equal(new Set(source).size, 600)
  // A section drawn whole names nothing it is cut from.
  assert.doesNotMatch(render(props(extractionModel(after), {comparing: false, highlighting: 0})), /data-projections-count-total/u)
})

test('a section is titled by everything it holds, not only what Breaking only leaves of it', async () => {
  const settable = api([
    declaration('type:Card', 'class Card', 'class'),
    declaration('property:Card.Number', 'string Number { get; set; }', 'property'),
  ])
  const readOnly = api([
    declaration('type:Card', 'class Card', 'class'),
    declaration('property:Card.Number', 'string Number { get; }', 'property'),
  ])
  const metadata = {
    compatibility: {
      ...compatibility,
      counts: {breaking: 1, additive: 0, compatible: 0, unknown: 0},
      changes: {'property:Card.Number': {level: 'breaking', reason: 'The setter was removed', findings: []}},
      notices: [],
    },
  }
  const model = await comparison(settable, readOnly)
  const markup = render({...props(model, {diff: true}), controls: {breakingOnly: true}, init: {mode: 'comparison', comparison: {metadata}}})
  assert.deepEqual(Object.keys(rowsOf(markup)), ['property:Card.Number'])
  assert.match(markup, /<span class="pk-group-label[^"]*" title="Declarations">/u)
  assert.doesNotMatch(markup, />Components</u)
})

test("a pane's section is titled by its own revision's declarations", async () => {
  const pet = declaration('schema:Pet', 'object', 'schema')
  const model = await comparison(api([pet]), api([pet, declaration('class:Pets', 'class Pets', 'class')]))
  const title = markup => /<span class="pk-group-label[^"]*" title="([^"]+)">/u.exec(markup)?.[1]
  assert.equal(title(render(props(model, {progress: 0}))), 'Components')
  assert.equal(title(render(props(model, {progress: 1}))), 'Declarations')
  assert.equal(title(render(props(model, {diff: true}))), 'Declarations')
})

test("a Laravel application's middleware is listed with its routes", () => {
  const sections = declarationSections(
    api([
      declaration('route:/tickets GET|HEAD', 'App\\Http\\Controllers\\TicketController@index middleware [web]', 'route'),
      declaration('middleware:group:web', 'append App\\Http\\Middleware\\HandleInertiaRequests', 'middleware'),
    ]),
  )
  assert.equal(sections.get('middleware:group:web'), 'routes')
})

test("a row's section is its shown revision's, looked up by its entity's ID", () => {
  const contains = (from, to) => ({id: `contains:${from}:${to}`, kind: 'contains', from, to})
  const operation = declaration('operation:get', 'get()', 'operation')
  const schema = declaration('schema:Pet', 'object', 'schema')
  const property = declaration('property:id', 'id: string', 'property')
  // The property moves from the operation into the schema.
  const sections = {
    before: declarationSections({...api([operation, schema, property]), relationships: [contains('operation:get', 'property:id')]}),
    after: declarationSections({...api([operation, schema, property]), relationships: [contains('schema:Pet', 'property:id')]}),
  }
  const moved = {id: 'property:id', status: 'unchanged', before: property, after: property}
  assert.equal(rowSection(moved, sections, undefined), 'declarations', "the diff draws After's")
  assert.equal(rowSection(moved, sections, 'before'), 'routes', "a Before pane draws Before's")
  assert.equal(rowSection(moved, sections, 'after'), 'declarations')
  // A removed declaration is drawn where Before had it.
  assert.equal(rowSection({id: 'property:id', status: 'removed', before: property}, sections, undefined), 'routes')
  // A change's ID need not be its entity's.
  assert.equal(rowSection({id: 'change:get', status: 'modified', before: operation, after: operation}, sections, undefined), 'routes')
})

test('the declaration limit counts what is drawn: declarations outside folds and an opened run, never more', () => {
  const item = id => ({type: 'item', item: id})
  const entries = [item('a'), {type: 'fold', key: 'b', items: ['b', 'c', 'd'], open: true}, item('b'), item('c'), item('d'), item('e')]
  const limited = limitEntries(entries, 3)
  assert.deepEqual(
    limited.entries.map(entry => (entry.type === 'item' ? entry.item : `fold ${entry.key}`)),
    ['a', 'fold b', 'b', 'c'],
  )
  assert.equal(limited.drawn, 3)
  assert.equal(limited.total, 5)
  assert.equal(limitEntries(entries, 10).entries.length, entries.length)
  // Past the limit, what it keeps (the changes) is still drawn.
  const kept = limitEntries(entries, 3, id => id === 'e')
  assert.deepEqual(
    kept.entries.map(entry => (entry.type === 'item' ? entry.item : `fold ${entry.key}`)),
    ['a', 'fold b', 'b', 'c', 'e'],
  )
  assert.equal(kept.drawn, 4)
})

test('a name shared in one revision is the readable ID in both, so it does not read as a rename', async () => {
  const use = (id, signature) => ({...declaration(id, signature), label: 'use'})
  const search = {...declaration('tool:search', 'search(): void'), label: 'search'}
  const a = api([use('ts-api:(root):.:use', 'use(): void'), use('ts-api:(root):.%2Fvanilla:use', 'use(): void'), search])
  const b = api([use('ts-api:(root):.:use', 'use(force: boolean): void'), {...search, data: {signature: 'search(query: string): void'}}])
  const names = comparisonNames({before: a, after: b})
  assert.equal(names.before.get('ts-api:(root):.:use'), 'ts-api:(root):.:use')
  assert.equal(names.after.get('ts-api:(root):.:use'), 'ts-api:(root):.:use')
  // A name no other declaration has is its label, in both revisions, and the row shows no ID.
  assert.equal(names.before.get('tool:search'), 'search')
  assert.equal(names.after.get('tool:search'), 'search')
  const rows = rowsOf(render(props(await comparison(a, b), {diff: true})))
  assert.doesNotMatch(rows['tool:search'], /class="semantic-id"/u)
  const row = rows['ts-api:(root):.:use']
  assert.match(row, /class="semantic-id"/u)
  assert.doesNotMatch(row, /<del>ts-api/u, 'no struck-through name')
})

test('a modified declaration shows what changed besides its signature', async () => {
  const tool = (description, attributes, signature = 'search(query: string)') => ({
    ...declaration('search', signature),
    data: {signature, description, contract: {declaration: 'function', term: 'function', visibility: 'public', attributes}},
  })
  assert.deepEqual(dataChanges(tool('Finds code', []), tool('Finds code and issues', ['Obsolete'])), [
    {path: 'contract.attributes', before: [], after: ['Obsolete']},
    {path: 'description', before: 'Finds code', after: 'Finds code and issues'},
  ])
  // The signature diff shows a changed signature's contract; other fields still list.
  assert.deepEqual(dataChanges(tool('Finds code', []), tool('Finds all code', ['Obsolete'], 'search(query: string, limit: number)')), [
    {path: 'description', before: 'Finds code', after: 'Finds all code'},
  ])
  const row = rowsOf(
    render(props(await comparison(api([tool('Finds code', [])]), api([tool('Finds code and issues', [])])), {diff: true})),
  ).search
  assert.match(plain(row), /description.*Finds code.*Finds code and issues/u)
  // The values are parts of the row's change (`data-change-hue`), not changed items (`data-change`). A changed item
  // inside the row would make the kit draw the row as one holding changes, its Modified status muted.
  assert.match(row, /<del class="pk-value-mark" data-change-hue="removed">/u)
  assert.doesNotMatch(row, /data-change="/u)
  const same = rowsOf(render(props(await comparison(api([tool('Finds code', [])]), api([tool('Finds code', [])])), {diff: true}))).search
  assert.doesNotMatch(same, /api-data-changes/u, 'an unchanged row lists nothing more')
  // Null and empty values still read; the facts fade with the row's emphasis.
  const cleared = await comparison(api([tool('Finds code', ['Obsolete'])]), api([tool(null, [])]))
  const text = plain(rowsOf(render(props(cleared, {diff: true}))).search)
  assert.match(text, /contract\.attributes.*Obsolete.*\[\]/u, text)
  assert.match(text, /description.*Finds code.*null/u, text)
  assert.match(rowsOf(render(props(cleared, {diff: true, highlighting: 0}))).search, /--emphasis:0/u)
  // A row the comparison calls unchanged (its values within a volatile tolerance) lists nothing, whatever its data.
  const model = await comparison(api([tool('Finds code', [])]), api([tool('Finds code and issues', [])]))
  const unchanged = {...model, entities: model.entities.map(change => ({...change, status: 'unchanged'}))}
  assert.doesNotMatch(rowsOf(render(props(unchanged, {diff: true}))).search, /api-data-changes/u)
})

test("a contract change under an unchanged signature lists what changed in the renderer's terms, never JSON", async () => {
  const [a, b] = [fixture('contract-only-before'), fixture('contract-only-after')]
  const pair = id => [a, b].map(extraction => extraction.entities.find(entity => entity.id === id))
  const changesOf = id => dataChanges(...pair(id))
  const id = name => `ts-api:%40acme%2Fedge:.:${name}`
  // An alias the signature names gains a union member: in a parameter's type, and in what a function returns.
  assert.deepEqual(changesOf(id('env')), [{path: 'parameter platform · union member', before: undefined, after: '"workerd"'}])
  assert.deepEqual(changesOf(id('platform')), [{path: 'returns · union member', before: undefined, after: '"workerd"'}])
  // An unexported options type changes in both of its object members: each property's change is listed once.
  assert.deepEqual(changesOf(id('guard')), [
    {path: 'parameter options · hash', before: 'hash?: Function', after: 'hash?: HashFunction'},
    {path: 'parameter options · realm', before: undefined, after: 'realm?: string'},
  ])
  // A property's type, and a list of objects by the items it gained, each as an object literal.
  assert.deepEqual(changesOf('ts-api%3A%2540acme%252Fedge%3A.%3AServer:instance:port'), [
    {path: 'union member', before: undefined, after: '8080'},
  ])
  assert.deepEqual(changesOf(id('Server')), [
    {path: 'contract.native.merged', before: undefined, after: '{ kind: "namespace", source: "server-node.ts" }'},
  ])
  // A contract value nested deeper than a line is named, never drawn.
  const nested = (merged, signature = 'interface Server') => ({
    ...pair(id('Server'))[0],
    data: {signature, contract: {declaration: 'interface', term: 'interface', visibility: 'public', native: {merged}}},
  })
  assert.deepEqual(dataChanges(nested([{at: {line: 1}}]), nested([{at: {line: 2}}])), [
    {path: 'contract', before: undefined, after: undefined, details: ['native.merged']},
  ])
  // Any other field's list of objects names the paths that changed in it, as the kit does (`changedDetails`).
  const route = pipes => ({...pair(id('Server'))[0], data: {signature: 'interface Server', pipes}})
  const pipes = guard => [{name: 'auth', guard}, {name: 'log'}]
  assert.deepEqual(dataChanges(route(pipes('jwt')), route(pipes('session'))), [
    {path: 'pipes', before: pipes('jwt'), after: pipes('session'), details: ['[0].guard'], more: 0},
  ])
  // Items match whatever their keys' order: only the item gained is listed.
  const merged = items => ({...nested(items), id: 'm'})
  assert.deepEqual(
    dataChanges(
      merged([{source: 'a.ts', kind: 'namespace'}]),
      merged([
        {kind: 'namespace', source: 'a.ts'},
        {kind: 'namespace', source: 'b.ts'},
      ]),
    ),
    [{path: 'contract.native.merged', before: undefined, after: '{ kind: "namespace", source: "b.ts" }'}],
  )
  const named = rowsOf(render(props(await comparison(api([nested([{at: {line: 1}}])]), api([nested([{at: {line: 2}}])])), {diff: true})))
  assert.match(plain(named[id('Server')]), /contract\s*details changed: native\.merged/u)
  const code = /<code[^>]*>(.*?)<\/code>/u.exec(named[id('Server')].slice(named[id('Server')].indexOf('details changed')))?.[1]
  assert.equal(plain(code ?? ''), 'native.merged', 'the path is code')
  const rows = rowsOf(render(props(await comparison(a, b), {diff: true})))
  for (const name of ['env', 'platform', 'guard', 'Server']) {
    const text = plain(rows[id(name)])
    assert.doesNotMatch(text, /\[\{|\{"/u, `${name} draws no JSON: ${text}`)
  }
  assert.match(plain(rows[id('guard')]), /parameter options · hash.*hash\?: Function.*hash\?: HashFunction/u)
  assert.match(plain(rows[id('Server')]), /contract\.native\.merged.*kind: &quot;namespace&quot;, source: &quot;server-node\.ts&quot;/u)
})

test("contract facts read as a parameter's optionality, passing, variadic flag and default, and as overloads", () => {
  const type = text => ({text, union: [{text}]})
  const parameter = (name, extra = {}) => ({name, type: type('T'), optional: false, variadic: false, passing: 'value', ...extra})
  const fn = signatures => ({
    id: 'f',
    kind: 'function',
    label: 'f',
    data: {signature: 'f(…)', contract: {declaration: 'function', term: 'function', visibility: 'public', signatures}},
  })
  const was = fn([{parameters: [parameter('a'), parameter('b')], returns: type('void')}])
  const now = fn([
    {
      parameters: [parameter('a', {optional: true, passing: 'ref', default: '1'}), parameter('b', {variadic: true})],
      returns: type('void'),
      typeParameters: [{name: 'T', constraints: ['Base']}],
    },
  ])
  assert.deepEqual(
    dataChanges(was, now).map(change => `${change.path}: ${change.before} → ${change.after}`),
    [
      'type parameter T: undefined → T extends Base',
      'parameter a · optionality: required → optional',
      'parameter a · passing: value → ref',
      'parameter a · default: undefined → 1',
      'parameter b · variadic: single → variadic',
    ],
  )
  const overloads = fn([...now.data.contract.signatures, {parameters: [], returns: type('void')}])
  assert.deepEqual(dataChanges(now, overloads), [{path: 'overload 2', before: undefined, after: '() → void'}])
  // An added overload keeps what its line doesn't say: an alias's members, generic constraints, passing, attributes.
  const detailed = fn([
    ...now.data.contract.signatures,
    {
      typeParameters: [{name: 'K', constraints: ['string']}],
      parameters: [{...parameter('options', {attributes: ['in']}), type: {text: 'Options', union: [{text: '{ hash: Hasher }'}]}}],
      returns: {text: 'Mode', union: [{text: '"a"'}, {text: '"b"'}]},
    },
  ])
  assert.deepEqual(
    dataChanges(now, detailed).map(change => `${change.path}: ${change.before} → ${change.after}`),
    [
      'overload 2: undefined → (options: Options) → Mode',
      'overload 2 · type parameter K: undefined → K extends string',
      'overload 2 · parameter options · passing: undefined → value',
      'overload 2 · parameter options · attributes: undefined → in',
      'overload 2 · parameter options · union member: undefined → { hash: Hasher }',
      'overload 2 · returns · union member: undefined → "a"',
      'overload 2 · returns · union member: undefined → "b"',
    ],
  )
  // Extractors sort union members by text, so changed object members are matched by what they share, not position.
  const union = (...members) =>
    fn([{parameters: [{...parameter('event'), type: {text: 'Event', union: members.map(text => ({text}))}}], returns: type('void')}])
  assert.deepEqual(
    dataChanges(
      union('{ id: number; kind: "x" }', '{ kind: "y"; name: string }'),
      union('{ kind: "y"; name: number }', '{ kind: "x"; zid: number }'),
    ).map(change => `${change.path}: ${change.before} → ${change.after}`),
    [
      'parameter event · zid: undefined → zid: number',
      'parameter event · id: id: number → undefined',
      'parameter event · name: name: string → name: number',
    ],
  )
  // Quoted property names are whole names, spaces, colons and escapes included: distinct ones are never merged.
  assert.deepEqual(
    [...(objectMembers(`{ "x y": A; "x z": B; 'a:b'?: C; "a\\"b": D; "a\\"c": E }`)?.keys() ?? [])],
    [`"x y"`, `"x z"`, `'a:b'`, `"a\\"b"`, `"a\\"c"`],
  )
  assert.deepEqual(
    dataChanges(union('{ kind: "x"; "x y": number; "x z": string }'), union('{ kind: "x"; "x y": number; "x z": boolean }')).map(
      change => `${change.path}: ${change.before} → ${change.after}`,
    ),
    ['parameter event · "x z": "x z": string → "x z": boolean'],
  )
  // A contract only one revision has is compared fact by fact too, never drawn whole.
  const bare = {...was, data: {signature: was.data.signature}}
  const added = dataChanges(bare, was)
  assert.ok(
    added.every(change => typeof change.after !== 'object'),
    JSON.stringify(added),
  )
  assert.deepEqual(
    added.find(change => change.path === 'overload 1'),
    {path: 'overload 1', before: undefined, after: '(a: T, b: T) → void'},
  )
  // An overload inserted early reads as added, the ones after it lined up with themselves rather than retyped.
  const taking = text => ({parameters: [{...parameter('a'), type: type(text)}], returns: type('void')})
  assert.deepEqual(dataChanges(fn([taking('number'), taking('string')]), fn([taking('boolean'), taking('number'), taking('string')])), [
    {path: 'overload 1', before: undefined, after: '(a: boolean) → void'},
    {path: 'overload 1 · parameter a · passing', before: undefined, after: 'value'},
  ])
  // A singleton's primitive is a fact too, beside another change of the same parameter.
  const primitive = (extra, kind) =>
    fn([{parameters: [{...parameter('a', extra), type: {text: 'number', union: [{text: 'number', ...kind}]}}], returns: type('void')}])
  assert.deepEqual(
    dataChanges(primitive({}, {}), primitive({optional: true}, {primitive: 'number'})).map(change => change.path),
    ['parameter a · optionality', 'parameter a · number primitive'],
  )
  // Past the pairing budget, a union's changed object members are lost and gained whole.
  const many = kind => union(...Array.from({length: 101}, (_, index) => `{ k: "${index}"; v: ${kind} }`))
  const whole = dataChanges(many('number'), many('string'))
  assert.equal(whole.length, 202)
  assert.ok(whole.every(change => change.path === 'parameter event · union member'))
})

test("a changed field's value is code in monospace, but for the fields that hold words", async () => {
  const session = (options, reason) => ({
    id: 'live_session:account',
    kind: 'live_session',
    label: 'account',
    data: {signature: options.join(', '), options, reason},
  })
  const was = session(['on_mount: [{Auth, :ensure_authenticated}]'], 'the path is computed')
  const now = session(['on_mount: [{Auth, :ensure_authenticated}]', 'layout: {Layouts, :account}'], 'the path is now computed')
  const row = rowsOf(render(props(await comparison(api([was]), api([now])), {diff: true})))['live_session:account']
  const marks = [...row.matchAll(/<(del|ins) class="pk-value-mark".*?<\/\1>/gsu)].map(([mark]) => mark)
  const code = text => marks.filter(mark => plain(mark).includes(text)).map(mark => mark.includes('data-projections-identifier'))
  assert.deepEqual(code('on_mount'), [true, true], 'route options are code')
  assert.deepEqual(code('the path'), [false, false], 'a reason is words')
  assert.equal(fieldIsCode('description'), false)
  assert.equal(fieldIsCode('contract.type.text'), true)
})

test("folds and notices name declarations with the definition's noun for their kind", () => {
  const kinds = {function: {noun: {singular: 'tool', plural: 'tools'}}}
  const fn = declaration('a', 'a()'),
    type = declaration('T', 'type T', 'type')
  assert.equal(declarationNoun([fn, fn], kinds, 2), 'tools')
  assert.equal(declarationNoun([fn], kinds, 1), 'tool')
  assert.equal(declarationNoun([fn, type], kinds, 2), 'declarations', 'kinds with different nouns')
  assert.equal(declarationNoun([fn, fn], undefined, 2), 'declarations')
  const method = declaration('m', 'm()', 'method')
  const same = {...kinds, method: {noun: {singular: 'tool', plural: 'tools'}}}
  assert.equal(declarationNoun([fn, method], same, 2), 'tools', 'kinds naming the same noun separately')
})

test('attributes follow the signature; a changed one marks its change in place, a quiet one with less emphasis', async () => {
  const operation = (security, pattern, extra = []) => ({
    ...declaration('operation:get', 'get(itemId) → 200: Item', 'operation'),
    data: {
      signature: 'get(itemId) → 200: Item',
      attributes: [{name: 'security', value: security}, ...extra, {name: 'itemId pattern', value: pattern, quiet: true}],
    },
  })
  const a = operation('oauth(items:read)', '^[0-9]+$', [{name: 'x-acme-permission', value: 'items.read'}])
  const b = operation('oauth(items:read, items:write)', '^[0-9]{1,9}$', [{name: 'x-lifecycle', value: 'beta'}])
  assert.deepEqual(
    attributeChanges(a, b).map(change => `${change.status} ${change.name}`),
    ['modified security', 'added x-lifecycle', 'modified itemId pattern', 'removed x-acme-permission'],
  )
  // The row draws them itself: they aren't listed again as other changes.
  assert.deepEqual(dataChanges(a, b), [])
  const row = rowsOf(render(props(await comparison(api([a]), api([b])), {diff: true})))['operation:get']
  // The signature is unchanged, so it reads plain; the changes are in the attributes.
  const signature = /<pre class="api-signature pk-label" data-projections-identifier="">(.*?)<\/pre>/u.exec(row)?.[1] ?? ''
  assert.deepEqual(
    [...signature.matchAll(/<span class="api-part">(.*?)<\/span><\/span>/gu)].map(match => plain(match[1])),
    ['get(itemId)', '→', '200: Item'],
  )
  assert.doesNotMatch(signature, /<(ins|del|mark)/u)
  assert.match(
    row,
    /<span class="api-attribute-name">security<\/span> <code class="api-attribute-value">.*<ins data-change-hue="added"><span class="pk-breakable">, <span class="pk-wbr"><\/span><span class="pk-token">items:<span class="pk-wbr"><\/span>write<\/span><\/span><\/ins>/u,
  )
  assert.match(row, /<ins class="api-attribute-change" data-change-hue="added">.*x-lifecycle/u)
  assert.match(row, /<del class="api-attribute-change" data-change-hue="removed">.*x-acme-permission/u)
  assert.match(row, /<span class="api-attribute" data-quiet=""><span class="api-attribute-name">itemId pattern<\/span>/u)
  assert.match(plain(row), /changed from “\^\[0-9\]\+\$” to “\^\[0-9\]\{1,9\}\$”/u)
  // Each pane shows its revision's attributes, marking those the other revision lacks or changes.
  const pane = rowsOf(render(props(await comparison(api([a]), api([b])), {progress: 1})))['operation:get']
  assert.match(pane, /x-lifecycle<\/span> <code class="api-attribute-value"><mark>beta<\/mark>/u)
  assert.doesNotMatch(pane, /x-acme-permission/u)
  // An extraction lists them plain.
  const alone = render(props(extractionModel(api([a])), {comparing: false, highlighting: 0}))
  // Each attribute is a word apart from the next, so a line breaks between them as between words.
  assert.match(plain(alone), /security oauth\(items:read\) x-acme-permission items\.read itemId pattern/u)
  assert.doesNotMatch(alone, /<(ins|del|mark)/u)
})

test('a row the comparison counts unchanged shows its attributes unmarked', () => {
  const operation = value => ({
    ...declaration('get', 'get()', 'operation'),
    data: {signature: 'get()', attributes: [{name: 'x-build', value}]},
  })
  const row = {id: 'get', status: 'unchanged', before: operation('41'), after: operation('42')}
  for (const side of [undefined, 'after']) {
    const markup = renderToStaticMarkup(createElement(Attributes, {row, side, emphasized: true}))
    assert.doesNotMatch(markup, /<(ins|del|mark)|changed from/u)
    assert.match(plain(markup), /x-build 42/u)
  }
})

test('a signature wraps only between its parameters, each part whole', () => {
  const text = 'listPets(query limit?: integer = 20, query status?: "a" | "b") → 200: Pet[], default: Error'
  const breaks = parameterBreaks(text)
  assert.deepEqual(
    partsAt([{text}], breaks).map(part => part.map(run => run.text).join('')),
    ['listPets(query limit?: integer = 20,', 'query status?: "a" | "b")', '→', '200: Pet[],', 'default: Error'],
  )
  // A top-level union breaks between its members; arrows are not brackets.
  assert.deepEqual(
    partsAt([{text: '"a" | "b"'}], parameterBreaks('"a" | "b"')).map(part => part[0].text),
    ['"a"', '|', '"b"'],
  )
  assert.deepEqual(parameterBreaks('(f: (a: A, b: B) => C) => D'), [])
  // Runs are cut where the parts are.
  assert.deepEqual(
    partsAt(
      [
        {text: 'f(a, ', kind: 'same'},
        {text: 'b, c)', kind: 'added'},
      ],
      [4, 7],
    ),
    [[{text: 'f(a,', kind: 'same'}], [{text: 'b,', kind: 'added'}], [{text: 'c)', kind: 'added'}]],
  )
})

test('an unclassified comparison keeps its change status in a column of one width, not a line under the row', async () => {
  const model = await comparison()
  const markup = render(props(model, {diff: true}))
  assert.match(markup, /<div class="api-declarations" data-status-column="">/u)
  assert.match(markup, /style="--pk-status-width:11ch"/u)
  assert.doesNotMatch(render(props(extractionModel(before), {comparing: false, highlighting: 0})), /data-status-column/u)
  assert.doesNotMatch(render(await classified({diff: true})), /data-status-column/u)
})

test("a changed signature's runs are in source order, each insert in place, and its parts cut them there", () => {
  const head = '-Recurse <switch> · alias '
  // `s`, `r` and `t` are aliases, not endings.
  /* eslint-disable words/no-derived-plurals -- the cases append alias letters, not a plural */
  for (const [where, was, now, inserted] of [
    ['end', `${head}s`, `${head}s, r`, [', r']],
    ['start', `${head}s`, `${head}r, s`, ['r, ']],
    ['middle', `${head}s, t`, `${head}s, r, t`, ['r, ']],
    /* eslint-enable words/no-derived-plurals */
  ]) {
    const segments = signatureSegments(was, now)
    assert.equal(signatureLayout(segments), 'inline', where)
    assert.deepEqual(
      segments.filter(segment => segment.kind === 'added').map(segment => segment.text),
      inserted,
      where,
    )
    assert.ok(!segments.some(segment => segment.kind === 'removed'), where)
    const tokens = signatureTokens(segments, 'after')
    assert.equal(tokens.map(token => token.text).join(''), now, where)
    const parts = partsAt(tokens, parameterBreaks(now)).map(part => part.map(run => run.text).join(''))
    assert.equal(parts.join(' '), now, where)
  }
})

test('a line break ends a part, and is kept between parts, so each overload starts its own line', () => {
  const was = 'def make(name: str, /, *, base: None = None) -> type[Model]\ndef make(name: str, /, *, base: type[T]) -> type[T]'
  const now = was.replaceAll('base:', 'strict: bool, base:')
  assert.deepEqual(
    partsAt([{text: now}], parameterBreaks(now)).map(part => part.map(run => run.text).join('')),
    [
      'def make(name: str,',
      '/,',
      '*,',
      'strict: bool,',
      'base: None = None) -> type[Model]',
      'def make(name: str,',
      '/,',
      '*,',
      'strict: bool,',
      'base: type[T]) -> type[T]',
    ],
  )
  // Drawn, no part holds a line break, and the one between the overloads is kept, not turned into a space.
  for (const markup of [
    renderToStaticMarkup(createElement(Plain, {text: now})),
    renderToStaticMarkup(createElement(Segments, {segments: signatureSegments(was, now)})),
  ]) {
    assert.equal(markup.match(/class="api-part"/gu)?.length, 10)
    // Its one line break is between two parts.
    assert.equal(markup.split('\n').length, 2)
    assert.match(markup, /<\/span>\n<span class="api-part">/u)
  }
})

test('a list item that is a string is quoted, so it never reads as another scalar', () => {
  assert.deepEqual(itemTexts([1, '1', true, 'true', null]), ['1', '"1"', 'true', '"true"', 'null'])
  assert.deepEqual(itemTexts([{kind: 'namespace', line: 3}]), ['{ kind: "namespace", line: 3 }'])
})
