import type {DetailEvidence} from '../../details/evidence.js'
import type {RowDetails} from '../../details.js'
import {cn} from '../lib/utils.js'
import {statusTone} from '../views.js'
import type {DetailPanelProps} from '../detail-panel.js'
import {chip, heading, section, words} from './style.js'

/** Where in the code: each file as a link, an open request or text, then what it evidences and, if so, its side. */
export function Evidence({
  evidence,
  more,
  comparing,
  onOpen,
  evidenceLink,
  beforeLabel,
}: {
  evidence: readonly DetailEvidence[]
  more: number
  comparing: boolean
  onOpen: DetailPanelProps['onOpen']
  evidenceLink: DetailPanelProps['evidenceLink']
  beforeLabel: string
}) {
  const link = 'ph-evidence-link pj:min-w-0 pj:break-all pj:text-left pj:font-mono pj:text-xs pj:text-lens pj:hover:underline'
  return (
    <section className={cn('ph-detail-evidence', section)}>
      <h4 className={heading}>Where in the code</h4>
      <ul className="pj:flex pj:min-w-0 pj:flex-col pj:gap-1">
        {evidence.map(location => {
          const line = location.line !== undefined && location.line !== 0 ? location.line : undefined
          const text = `${location.path}${line === undefined ? '' : `:${String(line)}`}`
          const href = evidenceLink?.({path: location.path, ...(line === undefined ? {} : {line})}, location.side)
          return (
            <li
              key={`${location.side}:${text}`}
              className="pj:flex pj:min-w-0 pj:flex-wrap pj:items-baseline pj:gap-x-2"
              data-side={location.side}
            >
              {href && (
                <a className={link} href={href} target="_blank" rel="noreferrer noopener">
                  {text}
                </a>
              )}
              {!href && onOpen && (
                <button type="button" className={link} onClick={() => onOpen(location.path, location.line)}>
                  {text}
                </button>
              )}
              {!href && !onOpen && <code className="pj:break-all pj:font-mono pj:text-xs">{text}</code>}
              {location.kind && <span className="pj:text-muted-foreground">{words(location.kind)}</span>}
              {comparing && location.side === 'before' && <span className="pj:text-xs pj:text-muted-foreground">{beforeLabel}</span>}
            </li>
          )
        })}
      </ul>
      {more > 0 && <p className="pj:text-xs pj:text-muted-foreground">and {more} more</p>}
    </section>
  )
}

/** How each direction shows, and what a screen reader says for it: arrows are decorative, words aren't. */
const directions = {
  outgoing: {mark: '→', spoken: 'Outgoing to'},
  incoming: {mark: '←', spoken: 'Incoming from'},
  from: {mark: 'From', spoken: undefined},
  to: {mark: 'To', spoken: undefined},
} as const

/** The item's connections, each selecting its item, its change in the panel's one chip size. */
export function Connections({details, onSelect}: {details: RowDetails; onSelect: (rowId: string) => void}) {
  return (
    <section className={cn('ph-detail-connections', section)}>
      <h4 className={heading}>Connections</h4>
      <ul className="pj:-mx-1 pj:flex pj:min-w-0 pj:flex-col">
        {details.connections.map(connection => (
          <li key={`${connection.direction}:${connection.rowId}`}>
            <button
              type="button"
              className="ph-connection pj:flex pj:w-full pj:min-w-0 pj:items-center pj:gap-2 pj:rounded-sm pj:px-1 pj:py-0.5 pj:text-left pj:transition-colors pj:hover:bg-muted/60 pj:focus-visible:outline-hidden pj:focus-visible:ring-1 pj:focus-visible:ring-ring"
              data-connection-id={connection.rowId}
              data-direction={connection.direction}
              onClick={() => onSelect(connection.rowId)}
            >
              <Direction direction={connection.direction} />
              <span className="pj:min-w-0 pj:break-words pj:text-lens">{connection.label}</span>
              {(connection.direction === 'outgoing' || connection.direction === 'incoming') && connection.kind && (
                <span className="pj:min-w-0 pj:flex-1 pj:truncate pj:text-muted-foreground">{connection.kind}</span>
              )}
              {connection.parts.map(part => (
                <span key={part.label} className={cn(chip, 'pj:ml-auto', statusTone[part.hue])} data-change={part.hue}>
                  {part.label}
                </span>
              ))}
            </button>
          </li>
        ))}
      </ul>
      {details.moreConnections > 0 && <p className="pj:text-xs pj:text-muted-foreground">and {details.moreConnections} more</p>}
    </section>
  )
}

/** A connection's direction: an arrow, hidden from screen readers in favour of its words, or its word itself. */
function Direction({direction}: {direction: keyof typeof directions}) {
  const {mark, spoken} = directions[direction]
  if (spoken === undefined) return <span className="pj:shrink-0 pj:text-muted-foreground">{mark}</span>
  return (
    <span className="pj:shrink-0 pj:text-muted-foreground">
      <span aria-hidden="true">{mark}</span>
      <span className="pj:sr-only">{spoken}</span>
    </span>
  )
}
