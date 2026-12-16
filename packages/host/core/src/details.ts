import {rowItems, type Row, type ViewSubject} from './model.js'
import {changeParts, changeTags, type ChangePart} from './details/change.js'
import {rowConnections, type DetailConnection} from './details/connections.js'
import {rowEvidence, type DetailEvidence} from './details/evidence.js'
import {changedFields, itemFields, valueText, variedFields, type FieldChange, type VariedField} from './details/fields.js'
import {generatedFields, type GeneratedField} from './details/generated.js'
import {rowDetailLimits} from './constants.js'

/** What a detail card shows for a row: what changed, where in the code, and how it connects. */
export interface RowDetails {
  parts: ChangePart[]
  /** The comparator's classification of the change, as words ("Breaking", "Scope broadened"). */
  tags: string[]
  summary?: string
  /** Fields that changed (in a comparison), or the item's fields (in one extraction); unset values are left out. */
  fields: FieldChange[]
  /** How many more fields there are than `fields` lists. */
  moreFields: number
  /**
   * The change's volatile values that differ, within tolerance or beyond it, with their values. `fields` leaves them
   * out: a volatile value is listed here, neutrally, rather than as a change.
   */
  varied: VariedField[]
  /** The item's generated values, marked Generated; listed first, and left out of `fields` and `varied`. */
  generated: GeneratedField[]
  evidence: DetailEvidence[]
  moreEvidence: number
  connections: DetailConnection[]
  moreConnections: number
}

/**
 * The most of each list `rowDetails` returns: changed `fields` (default 12), `evidence` locations (default 6) and
 * `connections` per direction (default 6). The rest are counted in its `moreFields`, `moreEvidence` and
 * `moreConnections`.
 */
export interface RowDetailsLimits {
  fields?: number
  evidence?: number
  /** Per direction. */
  connections?: number
}

/**
 * Whether a row's field is listed with the others, not apart: varied values and generated ones and their bases have
 * their own lists. `hidden` is `generatedFields`'s.
 */
function listedApart(row: Row, hidden: ReadonlySet<string>): (field: FieldChange) => boolean {
  const variedPaths = new Set((row.varied ?? []).map(entry => entry.path))
  return field => !(field.path && (variedPaths.has(`/data${field.path}`) || hidden.has(`/data${field.path}`)))
}

/**
 * An unchanged row's present fields in a comparison, as they are on its after side (or its before side, for one only
 * there), without those listed apart: at most `limit`, and how many more.
 */
export function rowProperties(
  subject: ViewSubject,
  row: Row,
  limit: number = rowDetailLimits.fields,
): {fields: FieldChange[]; more: number} {
  const items = rowItems(subject, row)
  const item = items.after[0] ?? items.before[0]
  if (!item) return {fields: [], more: 0}
  const {hidden} = generatedFields(subject, row, items)
  const fields = itemFields(item, items.after[0] ? 'after' : 'before')
    .filter(field => valueText(field.after) !== undefined)
    .filter(listedApart(row, hidden))
  return {fields: fields.slice(0, limit), more: Math.max(0, fields.length - limit)}
}

/**
 * What a detail card shows for a row: its change (parts, the comparator's tags and summary) and the fields that
 * changed, old and new; its evidence (the after side's, then before-side files the after side doesn't name); and its
 * connections: an entity's outgoing and incoming relationships, or a relationship's endpoints. `rows` are the
 * subject's rows (`subjectRows`), to find connections.
 */
export function rowDetails(subject: ViewSubject, row: Row, rows: readonly Row[], limits: RowDetailsLimits = {}): RowDetails {
  const maxFields = limits.fields ?? rowDetailLimits.fields
  const maxEvidence = limits.evidence ?? rowDetailLimits.evidence
  const items = rowItems(subject, row)
  const comparing = subject.mode === 'comparison'
  const {generated, hidden} = generatedFields(subject, row, items)
  const fields = (
    comparing ? changedFields(items.before[0], items.after[0], row) : items.after.slice(0, 1).flatMap(item => itemFields(item, 'after'))
  ).filter(listedApart(row, hidden))
  const evidence = rowEvidence(items)
  const {connections, more} = rowConnections(row, rows, limits.connections ?? rowDetailLimits.connections)
  return {
    parts: changeParts(row),
    tags: changeTags(subject, row.id),
    ...(row.summary ? {summary: row.summary} : {}),
    fields: fields.slice(0, maxFields),
    moreFields: Math.max(0, fields.length - maxFields),
    varied: variedFields(row, items.before[0], items.after[0]),
    generated,
    evidence: evidence.slice(0, maxEvidence),
    moreEvidence: Math.max(0, evidence.length - maxEvidence),
    connections,
    moreConnections: more,
  }
}
