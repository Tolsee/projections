import type {Entity} from '@githubnext/projections-schemas'
import {describeChange, type ListChange} from '@githubnext/projections-renderer-kit'
import {ChangeGlyph, ListChangeMark, ValueChange} from '@githubnext/projections-renderer-kit/react'
import {changedValue, changedValueOf, identifier, keyed, type EntityChange} from '@githubnext/projections-renderer-sdk/presentation'
import type {ReactNode} from 'react'
import {Breakable} from './measure.js'
import {wrapCut} from './wrap.js'
import {textMetrics} from './text.js'
import {rowShows, type ChangeLine} from './change-lines.js'
import {typeChange} from './types.js'
import {listChangeLines, listChangeText, type ListFragment} from './list-change.js'
import type {DatabaseTransition} from './transition.js'
import {pixelTolerance} from './constants.js'

/** How a card draws its text in lines (the layout's `lines`). */
export type Wrap = DatabaseTransition['lines']
/** Whether a slot of `height` holds one line: then its text is drawn whole on it. */
export const oneLine = (height: number) => height <= 2 * textMetrics.rowPad + textMetrics.line + pixelTolerance

/**
 * A column row's status as its icon alone, tinted and faded with emphasis, in
 * a fixed two-character cell reserved on every row so names and types keep
 * nearly all their room. A renamed and changed column shows the change's icon
 * (its new name already shows the rename). The word stays in the DOM for
 * assistive technology, and as the cell's tooltip; table headers show it.
 */
export function GlyphStatus({change, emphasis}: {change: EntityChange<Entity>; emphasis: number}) {
  return <ChangeGlyph className="database-glyph" change={change} emphasis={emphasis} description={describeColumn(change)} />
}

/** A column's change in words, with its type change: `Modified, type varchar(120) to varchar(200)`. */
export function describeColumn(change: EntityChange<Entity>): string {
  const retyped = typeChange(change)
  return retyped ? `${describeChange(change)}, ${retyped}` : describeChange(change)
}

/** Whether a field's line names what changed in its words alone, its value too deep or long to draw (`otherFields`). */
const namesChange = (line: ChangeLine) => line.key.startsWith('field-') && line.before === undefined && line.after === undefined

/**
 * A row's change lines in the diff, each in its own row slot under the row:
 * what changed in words (`Type changed`, `Made required`), then the old value
 * struck through, right under the new one the row shows. A new value the row
 * doesn't show follows the old one. A list's change (`ChangeLine.list`) is drawn
 * as the list instead (`ListChangeText`).
 */
export function ChangeLines({
  lines,
  shows,
  slots,
  wrap,
}: {
  lines: readonly ChangeLine[]
  shows: (value: string) => boolean
  /** Each line's slot height: a taller slot wraps, the word first and each value whole under it. */
  slots: readonly number[]
  wrap: Wrap
}) {
  return lines.map((line, index) => {
    const shown = rowShows(line, shows)
    const fits = oneLine(slots[index] ?? 0)
    const value = (text: string | undefined) =>
      text === undefined ? undefined : <Breakable lines={wrap('type', text, fits, 'pill')} text={text} />
    if (line.list) {
      return (
        <span key={line.key} className={`database-slot database-change-line${fits ? '' : ' wrapped'}`}>
          <span className="database-change-word">{line.word}</span>
          <ListChangeText list={line.list} fits={fits} wrap={wrap} />
        </span>
      )
    }
    return (
      <span
        key={line.key}
        className={`database-slot database-change-line${fits ? '' : ' wrapped'}`}
        {...(line.of ? changedValueOf(line.of) : {})}
      >
        {/* A field's line without values names what changed in its words (`Options details changed: retry.limit`). */}
        <span className="database-change-word" {...(namesChange(line) ? changedValue : {})}>
          {line.word}
        </span>
        {(line.before !== undefined || line.after !== undefined) && (
          <ValueChange
            code
            layout={fits ? 'inline' : 'stacked'}
            before={value(line.before)}
            after={shown ? undefined : value(line.after)}
            className="database-change-values"
          />
        )}
        {shown && <span className="sr-only">, now {line.after}</span>}
      </span>
    )
  })
}

/**
 * A list's change as the list (`listChangeText`): `(sort_path) → (sort_path, +id)`, in exactly the lines the layout
 * broke it into, each a line of its own; an item the list gained or lost marked where it stands (the kit's
 * `ListChangeMark`), the items it kept and the punctuation plain.
 */
function ListChangeText({list, fits, wrap}: {list: ListChange; fits: boolean; wrap: Wrap}) {
  const {text, fragments} = listChangeText(list)
  const wrapped = wrap('type', text, fits, 'value')
  const lines = listChangeLines(fragments, wrapped)
  // Cut short (an item wider than a whole line), the list is whole in its tooltip, as `Breakable` text is.
  return (
    <code className="database-list-change" title={wrapCut(text, wrapped) ? text : undefined} {...changedValue} {...identifier}>
      {keyed(lines, line => line.map(fragment => fragment.text).join('')).map(([key, line]) => (
        <span key={key} className="database-line">
          {line.map((fragment, at) => fragmentNode(fragment, line[at - 1]))}
        </span>
      ))}
    </code>
  )
}

/** One fragment of a drawn list change: plain, or a gained or lost item's mark, which draws its sign (so the sign's own fragment draws nothing). */
function fragmentNode(fragment: ListFragment, previous: ListFragment | undefined): ReactNode {
  if (!fragment.change || fragment.role === 'punctuation') return fragment.text
  // A sign is drawn by its item's mark, which always follows it on its line (wrap.ts keeps them together).
  if (fragment.role === 'sign') return null
  return (
    <ListChangeMark key={`${fragment.item}`} change={fragment.change} sign={previous?.role === 'sign'}>
      {fragment.text}
    </ListChangeMark>
  )
}
