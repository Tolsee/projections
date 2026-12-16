import type {Entity} from '@githubnext/projections-schemas'
import type {EntityChange} from '@githubnext/projections-renderer-sdk/presentation'
import {formatValue, sameValue, type ListChange} from '@githubnext/projections-renderer-kit'
import {listChange} from './list-change.js'
import {otherFields} from './field-lines.js'
import {keyColumnNames, keyColumnsShown, keyType} from './vocabulary.js'
import {baseType, columnType} from './types.js'

/** One thing that changed about a row, in words, with the old and new values when there are any. */
export interface ChangeLine {
  /** `label`, `type`, `nullable`, `columns`, `order` or `fields`, or a key's `on-delete` or `on-update`. */
  key: string
  word: string
  /**
   * `word` as it follows another word, written out: a key's line under its column's marker reads `Foreign key columns
   * changed`. Absent, `word` as written.
   */
  phrase?: string
  before?: string
  after?: string
  /**
   * A list's change drawn as the list (`listChange`): both revisions whole, the items both keep unmarked and only the
   * ones gained or lost marked, `(sort_path) → (sort_path, +id)`, rather than the two values as pills.
   */
  list?: ListChange
  /**
   * The items whose change the line says, when they aren't the row's own: a column's key marker stands for a constraint
   * that has no row, so its lines under the column name it (`changedValueOf`).
   */
  of?: readonly string[]
}

const text = (value: unknown) => (typeof value === 'string' && value.length > 0 ? value : undefined)
export const both = (row: EntityChange<Entity>) => row.before !== undefined && row.after !== undefined

/**
 * What changed about a column, from its two versions only: its name
 * (`Renamed`), its shown type (`Type changed`, the native type when the
 * extractor knows it, else the declared one), its nullability (`Made
 * required`, `Made optional`), else each other field that changed, with its old and new value.
 */
export function columnChanges(row: EntityChange<Entity>): ChangeLine[] {
  const {before, after} = row
  if (!before || !after) return []
  const lines: ChangeLine[] = []
  if (before.label !== after.label) lines.push({key: 'label', word: 'Renamed', before: before.label, after: after.label})
  const from = baseType(before),
    to = baseType(after)
  const declared = [text(before.data?.type), text(after.data?.type)] as const
  if (from !== to) lines.push({key: 'type', word: 'Type changed', before: from, after: to})
  else if (declared[0] !== declared[1]) {
    // A declared type only one version has is shown alone, never as a change from or to `null` (`fieldStatus`).
    lines.push({
      key: 'type',
      word: 'Type changed',
      ...(declared[0] === undefined ? {} : {before: declared[0]}),
      ...(declared[1] === undefined ? {} : {after: declared[1]}),
    })
  }
  const was = before.data?.nullable === true,
    now = after.data?.nullable === true
  // Its shown type, which ends in `?` while it is nullable: `varchar(320)?` → `varchar(320)`.
  if (was !== now) {
    lines.push({key: 'nullable', word: was ? 'Made required' : 'Made optional', before: columnType(before), after: columnType(after)})
  }
  // Its other fields when nothing above changed: a type change takes its arguments with it (`maxLength`), and whether
  // a default is declared follows a changed default, which says it (Django declares `default=None` as `null` too).
  const defaultChanged = !sameValue(before.data?.default, after.data?.default)
  return lines.length ? lines : otherFields(before, after, defaultChanged ? ['hasDefault'] : [])
}

/**
 * A foreign key's referential action as written: Prisma's and SQL's word (`Cascade`, `SET NULL`), the last part of a
 * Django callable (`django.db.models.deletion.PROTECT`: `PROTECT`; the whole path when `qualified`), or `default` when
 * none is declared.
 */
export function referentialAction(value: unknown, {qualified = false}: {qualified?: boolean} = {}): string {
  if (typeof value === 'string' && value.length > 0) return value
  const callable = typeof value === 'object' && value !== null ? text((value as Record<string, unknown>).callable) : undefined
  if (callable) return qualified ? callable : callable.split('.').at(-1)!
  return value === undefined || value === null ? 'default' : formatValue(value)
}

/** Whether two declared actions differ: as declared, so a qualified callable's module counts, and unset is `default`. */
const declared = (value: unknown) => JSON.stringify(value ?? null)

/** A foreign key's referential actions, each a line when it changed: `On delete changed`, `On update changed`. */
const actions = [
  ['onDelete', 'on-delete', 'On delete changed'],
  ['onUpdate', 'on-update', 'On update changed'],
] as const

/** A key's own name: its database name, else its label. */
const keyName = (entity: Entity) => text(entity.data?.databaseName) ?? entity.label

/**
 * What changed about a key or index: its name (`Renamed`), the columns it covers, else their sort order, its kind, a foreign key's referential
 * actions (`On delete changed`, `Restrict` → `Cascade`), else its other changed fields.
 */
export function keyChanges(row: EntityChange<Entity>): ChangeLine[] {
  const {before, after} = row
  if (!before || !after) return []
  const lines: ChangeLine[] = []
  if (keyName(before) !== keyName(after)) {
    lines.push({key: 'label', word: 'Renamed', phrase: 'renamed', before: keyName(before), after: keyName(after)})
  }
  const columns = [keyColumnNames(before).join(', '), keyColumnNames(after).join(', ')] as const
  const ordered = [keyColumnsShown(before).join(', '), keyColumnsShown(after).join(', ')] as const
  if (columns[0] !== columns[1]) {
    const list = listChange(keyColumnsShown(before), keyColumnsShown(after))
    lines.push({
      key: 'columns',
      word: 'Columns changed',
      phrase: 'columns changed',
      before: ordered[0],
      after: ordered[1],
      ...(list ? {list} : {}),
    })
  } else if (ordered[0] !== ordered[1]) {
    lines.push({key: 'order', word: 'Sort order changed', phrase: 'sort order changed', before: ordered[0], after: ordered[1]})
  }
  if (keyType(before) !== keyType(after)) {
    lines.push({key: 'type', word: 'Kind changed', phrase: 'kind changed', before: keyType(before), after: keyType(after)})
  }
  for (const [field, key, word] of actions) {
    const from = before.data?.[field],
      to = after.data?.[field]
    if (declared(from) === declared(to)) continue
    // Short where that tells them apart; in full where it wouldn't (two modules' `PROTECT`).
    const qualified = referentialAction(from) === referentialAction(to)
    lines.push({key, word, before: referentialAction(from, {qualified}), after: referentialAction(to, {qualified})})
  }
  return lines.length
    ? lines
    : otherFields(
        before,
        after,
        actions.map(([field]) => field),
      )
}

/**
 * What changed about a key a column's marker stands for (a single-column primary or foreign key), as lines under the
 * column: its referential actions as they are (`On delete changed`), the rest named for the key (`Foreign key
 * renamed`), each keyed `key-…` so they never read as the column's own changes.
 */
export function markerChanges(row: EntityChange<Entity>, title: string): ChangeLine[] {
  return keyChanges(row).map(line =>
    line.key === 'on-delete' || line.key === 'on-update'
      ? {...line, of: [row.id]}
      : {...line, key: `key-${line.key}`, word: `${title} ${line.phrase ?? line.word}`, of: [row.id]},
  )
}

export {rowShows} from './field-lines.js'
