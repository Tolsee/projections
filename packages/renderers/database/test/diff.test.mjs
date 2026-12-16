import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {createElement} from 'react'
import {renderToStaticMarkup} from 'react-dom/server'
import {createNativeEngine} from '@githubnext/projections-engine/native'
import {
  changesScope,
  comparisonModel,
  extractionModel,
  scheduleSteps,
  scopedModel,
  stepEmphasis,
} from '@githubnext/projections-renderer-kit'
import {summaryCountText} from '@githubnext/projections-renderer-sdk/presentation'
// `npm test` compiles src/ (without the browser entry) to this cache directory first.
import {columnChanges, keyChanges, markerChanges, referentialAction, rowShows} from '../node_modules/.cache/test/change-lines.js'
import {createDatabaseDiff} from '../node_modules/.cache/test/diff.js'
import {databaseFacts} from '../node_modules/.cache/test/facts.js'
import {analyse, mergeValues} from '../node_modules/.cache/test/diff-states.js'
import {schemaMetrics} from '../node_modules/.cache/test/schema.js'
import {keyColumnsShown} from '../node_modules/.cache/test/vocabulary.js'
import {tablesStart} from '../node_modules/.cache/test/diff-start.js'
import {DatabaseRenderer} from '../node_modules/.cache/test/view.js'
import {listChangeLines, listChangeText} from '../node_modules/.cache/test/list-change.js'
import {wrapText} from '../node_modules/.cache/test/wrap.js'
import {platformIndex} from './fixtures.mjs'
import {databaseContext} from '../node_modules/.cache/test/scope.js'

const noop = () => undefined

const engine = createNativeEngine()
const scenarios = JSON.parse(readFileSync(new URL('../scenarios.json', import.meta.url), 'utf8')).scenarios
const load = value => (typeof value === 'string' ? JSON.parse(readFileSync(new URL(`../${value}`, import.meta.url), 'utf8')) : value)
async function modelOf(id) {
  const scenario = scenarios.find(item => item.id === id)
  const before = load(scenario.before),
    after = load(scenario.after)
  return comparisonModel(before, after, await engine.compare(before, after))
}
/** The facts the host's summary bar states, as words with their changes. */
const factsOf = async id =>
  databaseFacts(await modelOf(id)).map(
    fact => `${summaryCountText(fact.count, fact.noun)}${fact.added ? ` +${fact.added}` : ''}${fact.removed ? ` −${fact.removed}` : ''}`,
  )
const row = (model, id) => model.entities.find(item => item.id === id)
const column = (data, label = 'c') => ({id: 'c', kind: 'column', label, data})
const change = (before, after) => ({id: 'c', status: 'modified', before, after})

test("the summary bar's facts are what the kind counts can't say, in the schema's own words", async () => {
  // Tables, columns and keys added or removed are the bar's kind counts; type, nullability and names are facts.
  assert.deepEqual(await factsOf('prisma-shop'), ['2 column types changed', '5 enum values +2'])
  assert.deepEqual(await factsOf('django-library'), ['2 column types changed'])
  assert.deepEqual(await factsOf('organizations'), [])
  assert.deepEqual(await factsOf('cleanup'), ['1 column type changed', '1 column made required', '1 index renamed'])
  // A column that becomes or stops being a list changed type: `String` to `String[]`, `Int[]` to `Int`.
  assert.deepEqual(await factsOf('prisma-lists'), ['2 column types changed', '2 enum values'])
})

test('each fact filters to the rows it names and carries its icon', async () => {
  const model = await modelOf('cleanup')
  const facts = databaseFacts(model)
  assert.deepEqual(
    facts.map(fact => [fact.id, fact.icon, fact.ids]),
    [
      ['column-types', 'changed', ['column:Invoices.Number']],
      ['columns-required', undefined, ['column:Customers.BillingEmail']],
      ['index-renamed', 'renamed', ['index:UX_Invoices_Number']],
    ],
  )
  for (const fact of facts) for (const id of fact.ids) assert.ok(row(model, id), id)
  // One revision states only its enums' values, without changes.
  const scenario = scenarios.find(item => item.id === 'prisma-shop')
  const after = load(scenario.after)
  assert.deepEqual(
    databaseFacts(extractionModel(after)).map(fact => [fact.id, fact.count, fact.added, fact.removed]),
    [['enum-values', 5, undefined, undefined]],
  )
})

test("only what the row draws is left to it: another field's value that reads the same is still shown", () => {
  const shows = value => value === 'plan'
  assert.equal(rowShows({key: 'label', word: 'Renamed', before: 'tier', after: 'plan'}, shows), true)
  assert.equal(rowShows({key: 'field-default', word: 'Default changed', before: 'free', after: 'plan'}, shows), false)
})

test('column changes are stated only where the data supports them', async () => {
  assert.deepEqual(columnChanges(change(column({type: 'Int', nullable: true}), column({type: 'Int', nullable: false}))), [
    {key: 'nullable', word: 'Made required', before: 'Int?', after: 'Int'},
  ])
  assert.deepEqual(columnChanges(change(column({type: 'Int'}), column({type: 'Int', nullable: true}))), [
    {key: 'nullable', word: 'Made optional', before: 'Int', after: 'Int?'},
  ])
  assert.deepEqual(columnChanges(change(column({type: 'Int'}, 'a'), column({type: 'BigInt'}, 'b'))), [
    {key: 'label', word: 'Renamed', before: 'a', after: 'b'},
    {key: 'type', word: 'Type changed', before: 'Int', after: 'BigInt'},
  ])
  // A declared type behind an unchanged native type still reads as a type change; other fields are named verbatim.
  assert.deepEqual(
    columnChanges(
      change(column({type: 'CharField', databaseType: 'varchar(50)'}), column({type: 'SlugField', databaseType: 'varchar(50)'})),
    ),
    [{key: 'type', word: 'Type changed', before: 'CharField', after: 'SlugField'}],
  )
  assert.deepEqual(columnChanges(change(column({type: 'Int', check: null}), column({type: 'Int', check: 'x > 0'}))), [
    {key: 'field-check', word: 'Check changed', phrase: 'check changed', before: 'null', after: 'x > 0'},
  ])
  assert.deepEqual(columnChanges({id: 'c', status: 'added', after: column({type: 'Int'})}), [])
  // A list is part of the type, never a `List changed` field.
  assert.deepEqual(columnChanges(change(column({type: 'Int', list: true}), column({type: 'Int', list: false}))), [
    {key: 'type', word: 'Type changed', before: 'Int[]', after: 'Int'},
  ])
  // A field only one version has is added or removed, with its one value: never a change from or to `null`.
  assert.deepEqual(columnChanges(change(column({type: 'Int'}), column({type: 'Int', default: 0}))), [
    {key: 'field-default', word: 'Default added', phrase: 'default added', after: '0'},
  ])
  assert.deepEqual(columnChanges(change(column({type: 'Int', check: 'x > 0'}), column({type: 'Int'}))), [
    {key: 'field-check', word: 'Check removed', phrase: 'check removed', before: 'x > 0'},
  ])
  // Values that read alike though they differ are told apart as JSON.
  assert.deepEqual(columnChanges(change(column({type: 'String', default: null}), column({type: 'String', default: 'null'}))), [
    {key: 'field-default', word: 'Default changed', phrase: 'default changed', before: 'null', after: '"null"'},
  ])

  const cleanup = await modelOf('cleanup')
  assert.deepEqual(columnChanges(row(cleanup, 'column:Customers.BillingEmail')), [
    {key: 'nullable', word: 'Made required', before: 'character varying(320)?', after: 'character varying(320)'},
  ])
  assert.deepEqual(columnChanges(row(cleanup, 'column:Invoices.Number')), [
    {key: 'type', word: 'Type changed', before: 'character varying(64)', after: 'character varying(128)'},
  ])
  assert.deepEqual(keyChanges(row(cleanup, 'index:UX_Invoices_Number')), [
    {key: 'label', word: 'Renamed', phrase: 'renamed', before: 'IX_Invoices_Number', after: 'UX_Invoices_Number'},
  ])
  const django = await modelOf('django-library')
  assert.deepEqual(columnChanges(row(django, 'column:table%3Acatalog_author/name')), [
    {key: 'type', word: 'Type changed', before: 'varchar(120)', after: 'varchar(200)'},
  ])
  const prisma = await modelOf('prisma-shop')
  assert.deepEqual(columnChanges(row(prisma, 'column:table%3A%2FProduct/priceCents')), [
    {key: 'type', word: 'Type changed', before: 'Int', after: 'BigInt'},
  ])
})

test('an enum keeps removed values after the value they followed', () => {
  assert.deepEqual(mergeValues(['A', 'B', 'C'], ['A', 'C', 'D']), ['A', 'B', 'C', 'D'])
  assert.deepEqual(mergeValues(['X', 'A'], ['A']), ['X', 'A'])
})

const overlaps = (a, b) =>
  a.x < b.x + b.width - 1e-6 && b.x < a.x + a.width - 1e-6 && a.y < b.y + b.height - 1e-6 && b.y < a.y + a.height - 1e-6

test('the diff lays out both revisions once, without overlap', async () => {
  for (const id of ['prisma-shop', 'django-library', 'organizations', 'cleanup']) {
    for (const available of [1300, 360]) {
      const model = await modelOf(id)
      const {frame} = createDatabaseDiff(model, {available})
      const cards = new Set(frame.tables.map(table => table.change.id))
      // Every card of either revision is drawn.
      for (const entity of model.entities) {
        if (['table', 'view', 'enum'].includes((entity.after ?? entity.before).kind)) {
          assert.ok(cards.has(entity.id), `${id}: ${entity.id}`)
        }
      }
      for (const [index, table] of frame.tables.entries()) {
        for (const other of frame.tables.slice(index + 1)) {
          assert.ok(!overlaps(table.box, other.box), `${id} at ${available}: ${table.change.id}`)
        }
        // Rows, with their change lines, stay inside their card and never share a slot.
        let bottom = schemaMetrics.header
        for (const item of [...table.columns].toSorted((a, b) => a.top - b.top)) {
          assert.ok(item.top >= bottom, `${id}: ${item.change.id} overlaps the row above`)
          bottom = item.top + (1 + (item.lines?.length ?? 0)) * schemaMetrics.row
        }
        assert.ok(bottom <= table.box.height, `${id}: ${table.change.id} holds its rows`)
      }
    }
  }
})

test('the diff keeps removed things where they were and marks links by revision', async () => {
  const cleanup = createDatabaseDiff(await modelOf('cleanup'), {available: 1300}).frame
  const users = cleanup.tables.find(table => table.change.id === 'table:Users')
  assert.equal(users.change.status, 'removed')
  assert.equal(users.columns.length, 7, 'its columns and indexes stay in its card')
  assert.deepEqual(
    cleanup.links.filter(link => link.status !== 'unchanged').map(link => [link.dependent, link.status]),
    [['table:Users', 'removed']],
  )
  const billing = cleanup.tables.flatMap(table => table.columns).find(item => item.change.id === 'column:Customers.BillingEmail')
  assert.deepEqual(billing.lines, [
    {key: 'nullable', word: 'Made required', before: 'character varying(320)?', after: 'character varying(320)'},
  ])

  const prisma = createDatabaseDiff(await modelOf('prisma-shop'), {available: 1300}).frame
  const status = prisma.tables.find(table => table.change.id === 'enum:OrderStatus')
  assert.deepEqual(
    status.columns.map(value => [value.entity.label, value.change.status]),
    [
      ['PENDING', 'unchanged'],
      ['PAID', 'unchanged'],
      ['SHIPPED', 'unchanged'],
      ['CANCELLED', 'added'],
      ['REFUNDED', 'added'],
    ],
  )
  assert.deepEqual(
    prisma.links.filter(link => link.status === 'added').map(link => link.dependentColumn),
    ['column:table%3A%2FAddress/customerId', 'column:table%3A%2FOrder/shippingAddressId'],
  )
  // Hiding relationships draws no links and keeps every card.
  const hidden = createDatabaseDiff(await modelOf('prisma-shop'), {available: 1300, links: false}).frame
  assert.equal(hidden.links.length, 0)
  assert.equal(hidden.tables.length, prisma.tables.length)
})

const renderProps = (model, diff, highlighting = 1) => ({
  init: {},
  model,
  direction: 1,
  onOpen: noop,
  reportSteps: noop,
  declareControls: noop,
  onAction: () => noop,
  viewport: undefined,
  schedule: [],
  progress: 1,
  highlighting,
  emphasis: item => (highlighting && item.status !== 'unchanged' ? highlighting : 0),
  comparing: true,
  diff,
  selectedId: null,
  hoveredId: null,
  onSelect: noop,
  controls: {},
  options: {},
  reducedMotion: true,
  locale: 'en',
  rendererName: 'database',
})
const render = (model, diff, highlighting = 1) =>
  renderToStaticMarkup(createElement(DatabaseRenderer, renderProps(model, diff, highlighting)))

test('the diff marks changes in place, in words, and leaves the summary to the host', async () => {
  const model = await modelOf('cleanup')
  const html = render(model, true)
  assert.ok(!html.includes('pk-diff-summary') && !html.includes('1 column made required'))
  assert.match(html, /data-entity-id="table:Users"[^>]*data-change="removed"/u)
  assert.match(html, /data-entity-id="column:Customers.BillingEmail"[^>]*data-change="modified"/u)
  assert.ok(html.includes('Made required'))
  // The renamed index: its old name struck through under the new one, and both said in words.
  assert.ok(html.includes('<del class="pk-change-pill" data-change="removed"><span class="sr-only">was </span>'))
  assert.ok(html.includes('IX_Invoices_Number'))
  assert.match(html, /, now (<!-- -->)?UX_Invoices_Number/u)
  // Not in diff mode: no summary or change lines.
  const animated = render(model, false)
  for (const mark of ['database-spanning', 'database-change-line', 'data-diff']) assert.ok(!animated.includes(mark), mark)
})

test("a key marker says its change to assistive technology from emphasis 0.05, the kit's announce threshold", async () => {
  // The dropped table's primary key: its marker's text names the key and, once its emphasis is announced, the change.
  const model = await modelOf('cleanup')
  const said = highlighting => render(model, true, highlighting).includes('<span class="sr-only">Primary key, Removed</span>')
  assert.equal(said(0.05), true)
  assert.equal(said(0.049), false)
})

test("an index's sort order is drawn with its columns, and a change to it said", async () => {
  const model = await modelOf('index-order')
  assert.deepEqual(keyChanges(row(model, 'index:index_events_on_created_at')), [
    {key: 'order', word: 'Sort order changed', phrase: 'sort order changed', before: 'created_at', after: 'created_at desc'},
  ])
  const html = render(model, true)
  assert.match(html, /account_id, created_at desc/u)
  assert.match(html, /Sort order changed/u)
  // As each extractor declares it: Rails' one order for every column, Prisma's sortOrder per field, Django's orders.
  const index = data => ({id: 'i', kind: 'index', label: 'i', data})
  assert.deepEqual(keyColumnsShown(index({columns: ['a', 'b'], order: 'desc'})), ['a desc', 'b desc'])
  assert.deepEqual(keyColumnsShown(index({fields: [{name: 'a', sortOrder: 'Desc'}, {name: 'b'}]})), ['a desc', 'b'])
  assert.deepEqual(keyColumnsShown(index({columns: ['a', 'b'], orders: ['asc', 'desc']})), ['a', 'b desc'])
})

test("a key's lines under its column's marker read in the words declared for them, any other field as written", () => {
  const key = data => ({id: 'k', kind: 'constraint', label: 'k', data: {type: 'foreign-key', columns: ['a'], ...data}})
  assert.deepEqual(
    markerChanges(change(key({deferrable: false}), key({deferrable: true})), 'Foreign key').map(line => line.word),
    ['Foreign key deferrable changed'],
  )
  // A field nothing declares keeps its own case: no case is derived from its name.
  assert.deepEqual(
    markerChanges(change(key({TTL: 30}), key({TTL: 60})), 'Foreign key').map(line => line.word),
    ['Foreign key TTL changed'],
  )
})

test("a foreign key's referential actions read with their values, as each extractor writes them", () => {
  const key = data => ({id: 'k', kind: 'constraint', label: 'k', data: {type: 'foreign-key', columns: ['a'], ...data}})
  assert.deepEqual(keyChanges(change(key({onDelete: 'Restrict'}), key({onDelete: 'Cascade', onUpdate: 'Cascade'}))), [
    {key: 'on-delete', word: 'On delete changed', before: 'Restrict', after: 'Cascade'},
    {key: 'on-update', word: 'On update changed', before: 'default', after: 'Cascade'},
  ])
  assert.equal(referentialAction({callable: 'django.db.models.deletion.PROTECT'}), 'PROTECT')
  // Two callables of the same name in different modules are a change, read in full.
  assert.deepEqual(
    keyChanges(change(key({onDelete: {callable: 'old_policy.PROTECT'}}), key({onDelete: {callable: 'new_policy.PROTECT'}}))),
    [{key: 'on-delete', word: 'On delete changed', before: 'old_policy.PROTECT', after: 'new_policy.PROTECT'}],
  )
  // Unset and `null` both mean the default: no change.
  assert.deepEqual(keyChanges(change(key({onDelete: null}), key({}))), [])
  assert.equal(referentialAction(null), 'default')
  assert.equal(referentialAction('SET NULL'), 'SET NULL')
})

test("a single-column foreign key's change is said under its column, never as the column's own", async () => {
  // Only the Order → Customer key's onDelete changes; the key is drawn as customerId's FK marker.
  const scenario = scenarios.find(item => item.id === 'prisma-shop')
  const before = load(scenario.before)
  const after = structuredClone(before)
  const key = after.entities.find(
    entity => entity.kind === 'constraint' && entity.data?.type === 'foreign-key' && entity.data.target === 'table:/Customer',
  )
  key.data = {...key.data, onDelete: 'Cascade'}
  const model = comparisonModel(before, after, await engine.compare(before, after))
  const {union, lines} = analyse(model)
  const [markerColumn] = [...union.markers].find(([, marker]) => marker.key === row(model, key.id).id)
  // The line names the key it speaks for, so the key, which has no row of its own, shows what changed in it.
  assert.deepEqual(lines.get(markerColumn), [
    {key: 'on-delete', word: 'On delete changed', before: 'default', after: 'Cascade', of: [row(model, key.id).id]},
  ])
  const {frame} = createDatabaseDiff(model, {available: 1300})
  assert.ok(JSON.stringify(frame).includes('On delete changed'), 'the diff draws the line under the column')
  assert.deepEqual(
    databaseFacts(model).filter(fact => fact.id !== 'enum-values'),
    [],
    'no column reads as renamed or retyped',
  )
})

test("a marker key's changes are named for that key, though its column has other roles", async () => {
  // OrderLine.orderId is in the composite primary key and has its own foreign key: only that key is renamed.
  const before = load(scenarios.find(item => item.id === 'prisma-shop').before)
  const after = structuredClone(before)
  const key = after.entities.find(
    entity =>
      entity.kind === 'constraint' &&
      entity.data?.type === 'foreign-key' &&
      entity.data.table === 'table:/OrderLine' &&
      entity.data.columns?.[0] === 'orderId',
  )
  key.data = {...key.data, databaseName: 'OrderLine_order_fkey'}
  const model = comparisonModel(before, after, await engine.compare(before, after))
  const {union, lines} = analyse(model)
  const [markerColumn, marker] = [...union.markers].find(([, item]) => item.key === row(model, key.id).id)
  assert.notEqual(marker.title, 'Foreign key', 'the marker stands for more than the key')
  assert.deepEqual(
    lines.get(markerColumn).map(line => line.word),
    ['Foreign key renamed'],
  )
})

for (const [what, edit] of [
  [
    "a changed foreign key's onDelete",
    after => {
      const key = after.entities.find(
        entity => entity.kind === 'constraint' && entity.data?.type === 'foreign-key' && entity.data.target === 'table:/Customer',
      )
      key.data = {...key.data, onDelete: 'Cascade'}
    },
  ],
  [
    'a changed foreign-key column',
    after => {
      const foreignKeyColumn = after.entities.find(entity => entity.kind === 'column' && entity.label === 'customerId')
      foreignKeyColumn.data = {...foreignKeyColumn.data, nullable: !foreignKeyColumn.data?.nullable}
    },
  ],
]) {
  test(`the Changes scope keeps the table ${what} references, so its link has both ends`, async () => {
    // Only that changes: no table, other column or link does.
    const scenario = scenarios.find(item => item.id === 'prisma-shop')
    const before = load(scenario.before)
    const after = structuredClone(before)
    edit(after)
    const model = comparisonModel(before, after, await engine.compare(before, after))
    // Narrowed as the shell narrows it: the changes, their context, the rest of a shown table's columns folded.
    const scope = changesScope(model, {query: '', changesOnly: true, ids: null})
    const shown = new Set([...scope.shown, ...databaseContext(model, scope.changes)])
    const narrowed = scopedModel(model, shown, 'fold').model
    const tables = narrowed.entities
      .filter(entry => (entry.after ?? entry.before).kind === 'table')
      .map(entry => (entry.after ?? entry.before).label)
    assert.deepEqual(tables.toSorted(), ['Customer', 'Order'])
    const {frame} = createDatabaseDiff(narrowed, {available: 1300})
    const label = id => (row(narrowed, id)?.after ?? row(narrowed, id)?.before)?.label
    const references = frame.links.map(link => `${label(link.dependent)} → ${label(link.principal)}`)
    assert.ok(references.includes('Order → Customer'), `the link reaches Customer: ${references}`)
  })
}

test('a column that only gains or loses a key role reads as modified, with the role in words', async () => {
  // Payment.orderId stays; at After a foreign key to Order covers it (and its unique constraint goes).
  const orderId = 'column:table%3A%2FPayment/orderId'
  const scenario = scenarios.find(item => item.id === 'payments')
  const [before, after] = [load(scenario.before), load(scenario.after)]
  for (const [from, to, word, key] of [
    [before, after, 'Now a foreign key to Order', 'added'],
    [after, before, 'No longer a foreign key to Order', 'removed'],
  ]) {
    const model = comparisonModel(from, to, await engine.compare(from, to))
    assert.equal(row(model, orderId).status, 'unchanged', 'the column itself is unchanged')
    assert.deepEqual(analyse(model).lines.get(orderId), [{key: 'role-foreign', word}])
    const html = render(model, true)
    const own = html.slice(html.indexOf(`data-entity-id="${orderId}"`) - 200, html.indexOf(word) + word.length)
    assert.match(own, /<div[^>]*data-change="modified"[^>]*data-entity-id="column|data-entity-id="column[^>]*data-change="modified"/u)
    // The row's status is Modified; only the FK marker carries the key's own arrival or departure.
    assert.match(own, /data-change-status="modified"/u)
    assert.doesNotMatch(own, /data-change-status="(added|removed)"/u)
    assert.match(own, new RegExp(`class="database-key database-marker[^"]*"[^>]*data-change="${key}"`, 'u'))
  }
})

test('a foreign-key column added to an existing table is filled as added, its key part of its change', async () => {
  // Order gains a shipping address: its column and the foreign key over it arrive together.
  const model = await modelOf('prisma-shop')
  const id = 'column:table%3A%2FOrder/shippingAddressId'
  assert.equal(row(model, id).status, 'added')
  const html = render(model, true)
  const start = html.lastIndexOf('<div', html.indexOf(`data-entity-id="${id}"`))
  const own = html.slice(start, html.indexOf('</div>', start))
  assert.match(own.slice(0, own.indexOf('>')), /data-change="added"/u)
  assert.match(own.slice(0, own.indexOf('>')), /pk-region/u)
  // Its FK marker arrives with it, as a part of its change: a change mark of its own would make the row one holding
  // changes, drawn neutral.
  assert.match(own, /class="database-key database-marker database-marker-part"/u)
  assert.doesNotMatch(own.slice(own.indexOf('>') + 1), /data-change=/u)
})

test('a foreign key changed beside its changed column keeps its own mark', async () => {
  // Order.customerId is made optional while its foreign key gains an on-delete action: two changes, each marked.
  const before = load(scenarios.find(item => item.id === 'prisma-shop').after)
  const columnId = 'column:table%3A%2FOrder/customerId'
  const keyId = 'constraint:table%3A%2FOrder/foreign-key/%5B%22customerId%22%5D/table%3A%2FCustomer'
  const after = {
    ...before,
    entities: before.entities.map(item =>
      item.id === columnId
        ? {...item, data: {...item.data, nullable: true}}
        : item.id === keyId
          ? {...item, data: {...item.data, onDelete: 'Cascade'}}
          : item,
    ),
  }
  const model = comparisonModel(before, after, await engine.compare(before, after))
  assert.deepEqual([row(model, columnId).status, row(model, keyId).status], ['modified', 'modified'])
  const html = render(model, true)
  assert.match(html, new RegExp(`class="database-key database-marker"[^>]*data-entity-id="${keyId}"[^>]*data-change="modified"`, 'u'))
  // The key's line under the column names the key, not the column, whose own line says it was made optional.
  assert.ok(html.includes(`data-projections-changed-value="[&quot;${keyId}&quot;]"`), 'the on-delete line names its key')
})

test('a composite primary key over existing columns: each is part of it, each role its own line, in the animation too', async () => {
  // At Before, OrderLine has no primary key and productId no foreign key; at After both arrive over the same columns.
  const after = load(scenarios.find(item => item.id === 'prisma-shop').before)
  const dropped = new Set([
    'constraint:table%3A%2FOrderLine/primary-key/%5B%22orderId%22%2C%22productId%22%5D',
    'constraint:table%3A%2FOrderLine/foreign-key/%5B%22productId%22%5D/table%3A%2FProduct',
  ])
  const before = {
    ...after,
    entities: after.entities.filter(entity => !dropped.has(entity.id)),
    // The constraints' own relationships, and the column-to-column foreign key that names its constraint.
    relationships: after.relationships.filter(
      relationship =>
        !dropped.has(relationship.from) && !dropped.has(relationship.to) && !relationship.id.includes('productId%2522%255D%2Ftable'),
    ),
  }
  const model = comparisonModel(before, after, await engine.compare(before, after))
  const {lines} = analyse(model)
  const [orderId, productId] = ['orderId', 'productId'].map(name => `column:table%3A%2FOrderLine/${name}`)
  assert.deepEqual(lines.get(orderId), [{key: 'role-primary', word: 'Now part of the primary key'}])
  assert.deepEqual(lines.get(productId), [
    {key: 'role-primary', word: 'Now part of the primary key'},
    {key: 'role-foreign', word: 'Now a foreign key to Product'},
  ])
  // Animated, with no change lines: orderId's FK marker holds, yet its row is modified while the key's step shows, and
  // plain at both ends.
  const schedule = scheduleSteps(model)
  const glyphAt = (progress, highlighting) => {
    const markup = renderToStaticMarkup(
      createElement(DatabaseRenderer, {
        ...renderProps(model, false, highlighting),
        progress,
        schedule,
        emphasis: stepEmphasis(schedule, progress, highlighting),
      }),
    )
    const own = markup.slice(markup.indexOf(`data-entity-id="${orderId}"`))
    return own.slice(0, own.indexOf('</div>')).match(/data-change-status="(\w+)"/u)?.[1]
  }
  const statuses = new Set(Array.from({length: 39}, (_, index) => glyphAt((index + 1) / 40, 1)))
  assert.ok(statuses.has('modified'), 'modified in its step')
  assert.ok(!statuses.has('added'), "never the key's own arrival")
  for (const progress of [0, 1]) assert.equal(glyphAt(progress, 0), undefined, `plain at ${progress}`)
})

/** A schema of `count` tables, each with an Id key, two columns and foreign keys to up to two earlier tables. */
function largeSchema(count) {
  let seed = 7
  const random = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648
  const entities = [],
    relationships = []
  for (let index = 0; index < count; index++) {
    const table = `Table${index}`
    const targets = index ? [...new Set(Array.from({length: Math.floor(random() * 3)}, () => `Table${Math.floor(random() * index)}`))] : []
    entities.push({id: `table:${table}`, kind: 'table', label: table})
    for (const name of ['Id', 'Name', 'CreatedAt', ...targets.map(target => `${target}Id`)]) {
      entities.push({id: `column:${table}.${name}`, kind: 'column', label: name, data: {type: 'uuid', nullable: name !== 'Id'}})
      relationships.push({id: `contains:${table}.${name}`, kind: 'contains', from: `table:${table}`, to: `column:${table}.${name}`})
    }
    entities.push({id: `key:PK_${table}`, kind: 'primary-key', label: `PK_${table}`, data: {columns: ['Id']}})
    relationships.push(
      {id: `constraint:PK_${table}`, kind: 'constraint', from: `table:${table}`, to: `key:PK_${table}`},
      {id: `key-column:PK_${table}`, kind: 'key-column', from: `key:PK_${table}`, to: `column:${table}.Id`},
    )
    for (const target of targets) {
      const name = `FK_${table}_${target}`
      relationships.push({
        id: `relation:${name}`,
        kind: 'relation',
        from: `table:${table}`,
        to: `table:${target}`,
        data: {columns: [`${target}Id`], principalColumns: ['Id'], name},
      })
    }
  }
  return {protocolVersion: 0, schema: 'database/v0', entities, relationships}
}

test('a large schema at phone width wraps its ranks rather than stacking beside a gutter of lanes, and opens on its first table', () => {
  // 157 tables at a 390 px phone's width: stacked, the links' lanes would make a gutter wider than the view, left of
  // every table, and wider than the tables themselves.
  const available = 366
  const {frame} = createDatabaseDiff(extractionModel(largeSchema(157)), {available})
  assert.equal(frame.mode, 'columns')
  const boxes = frame.tables.map(table => table.box)
  assert.ok(new Set(boxes.map(box => box.x)).size > 1, 'the ranks are columns side by side')
  const first = boxes.reduce((best, box) => (box.y < best.y || (box.y === best.y && box.x < best.x) ? box : best))
  // Opened at the text floor, the schema is drawn larger than it fits: the view starts on its first table, whole.
  const view = {scale: 0.75, width: available, height: 676}
  const start = tablesStart(null, boxes, {x: 0, y: 0, width: frame.width, height: frame.height})(view)
  assert.ok(first.x * view.scale >= start.left, 'the first table starts in view')
  assert.ok((first.x + first.width) * view.scale <= start.left + view.width, 'the first table is whole in view')
  assert.ok(first.y * view.scale >= start.top && first.y * view.scale < start.top + view.height)
})

test("an index's columns change reads as its column list, the gained column marked in it", () => {
  const index = widened => platformIndex({widened}).entities.find(entity => entity.kind === 'index')
  const [line] = keyChanges(change(index(false), index(true)))
  assert.deepEqual(line.list, {before: [{text: 'sort_path'}], after: [{text: 'sort_path'}, {text: 'id', change: 'added'}]})
  assert.equal(listChangeText(line.list).text, '(sort_path)\u00a0→ (sort_path, +id)')
  // The row shows the new list whole, but not how it changed: the line always draws the list change.
  assert.equal(
    rowShows(line, value => value === 'sort_path, id'),
    false,
  )
  // Split across lines, each part keeps its item and mark, and a sign stays with its item.
  const {fragments} = listChangeText(line.list)
  const drawn = listChangeLines(fragments, ['(sort_path)\u00a0→ ', '(sort_path, +id)'])
  assert.deepEqual(
    drawn.map(parts => parts.map(part => part.text).join('')),
    ['(sort_path)\u00a0→ ', '(sort_path, +id)'],
  )
  assert.deepEqual(
    drawn[1].filter(part => part.change).map(part => [part.role, part.text]),
    [
      ['sign', '+'],
      ['item', 'id'],
    ],
  ) // Cut short by the layout, the last line keeps its ellipsis after the part it shows.
  const cutLines = listChangeLines(fragments, ['(sort_path)\u00a0→ ', '(sort_…'])
  assert.deepEqual(
    cutLines[1].map(part => part.text),
    ['(', 'sort_', '…'],
  )
})

test("an expression index's gained item keeps its sign on its own line, however the list wraps", () => {
  const expression = listChangeText({before: [{text: 'id'}], after: [{text: 'id'}, {text: '(lower(email))', change: 'added'}]})
  for (const room of [80, 96, 120, 160]) {
    const drawn = listChangeLines(
      expression.fragments,
      wrapText(expression.text, room, text => text.length * 8),
    )
    // A sign never ends a line: the item it marks follows it, so the addition is marked by more than hue.
    for (const line of drawn) assert.notEqual(line.at(-1)?.role, 'sign', `${room}`)
    const signed = drawn.flat().filter(part => part.change)
    assert.deepEqual(
      signed.slice(0, 2).map(part => part.role),
      ['sign', 'item'],
      `${room}`,
    )
  }
})
