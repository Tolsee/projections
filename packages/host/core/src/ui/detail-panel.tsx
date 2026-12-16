import {useId} from 'react'
import {X} from 'lucide-react'
import {rowDetails, rowProperties, type RowDetails} from '../details.js'
import type {FieldChange} from '../details/fields.js'
import {rowItems, rowTitles, type Row} from '../model.js'
import type {ProjectionController} from '../projection.js'
import {Button} from './components/button.js'
import {cn} from './lib/utils.js'
import type {DetailCardProps} from './detail-card/props.js'
import {RendererDetailSections} from './detail-card/renderer-details.js'
import {GeneratedList} from './detail-card/generated.js'
import {VariedList} from './detail-card/values.js'
import {RuleViolations} from './verification.js'
import {Prose} from './prose.js'
import {statusTone} from './views.js'
import {Connections, Evidence} from './detail-panel/sections.js'
import {chip, confidenceWords, facts, heading, section, words} from './detail-panel/style.js'

/** The props of `DetailPanel`: the card's, without where it floats. */
export type DetailPanelProps = Pick<
  DetailCardProps,
  'projection' | 'onOpen' | 'evidenceLink' | 'beforeLabel' | 'renderDetails' | 'evidence'
> & {className?: string}

/**
 * The selection's details as a panel the frame docks beside the whole view (or under it on a narrow one), rather than
 * a card floating over the stage: the item, its kind and ID and its change in one header row level with the toolbar;
 * what changed, only the fields that did, as before → after, or once, quietly, that nothing did, then the item's
 * properties; the renderer's own sections; the rules it breaks; where in the code, each file with what it evidences; and
 * its connections, each selecting its item. Facts show once, confidence only where it isn't authoritative, and code
 * (IDs and paths) alone is monospace. Close clears the selection. Renders nothing with nothing selected.
 */
export function DetailPanel({
  projection: p,
  onOpen,
  evidenceLink,
  beforeLabel = 'Before',
  renderDetails,
  evidence = true,
  className,
}: DetailPanelProps) {
  const id = useId()
  const row = p.selectedRow
  if (!row) return null
  const details = rowDetails(p.subject, row, p.rows)
  const comparing = p.subject.mode === 'comparison'
  const titleId = `${id}-title`
  const close = () => p.select(null)
  return (
    <aside
      className={cn('ph-detail-panel pj:flex pj:min-h-0 pj:min-w-0 pj:flex-col pj:overflow-y-auto pj:bg-background pj:text-sm', className)}
      aria-labelledby={titleId}
      data-detail-panel={row.id}
    >
      <header className="ph-detail-panel-header pj:sticky pj:top-0 pj:z-1 pj:flex pj:min-w-0 pj:shrink-0 pj:items-center pj:gap-2 pj:border-b pj:border-divider pj:bg-surface-header pj:p-1 pj:pl-4">
        <h3 id={titleId} tabIndex={-1} className="pj:flex pj:min-w-0 pj:flex-1 pj:items-baseline pj:gap-2 pj:focus-visible:outline-hidden">
          <span className="pj:truncate pj:font-semibold">{rowTitles(p.subject)(row)}</span>
          <span className="pj:truncate pj:text-xs pj:font-normal pj:text-muted-foreground">
            {words(row.kind)} · <code className="pj:font-mono">{row.id}</code>
          </span>
        </h3>
        {details.parts.map(part => (
          <span key={part.label} className={cn(chip, statusTone[part.hue])} data-change={part.hue}>
            {part.label}
          </span>
        ))}
        <Button type="button" variant="ghost" size="icon" className="pj:h-8 pj:w-8 pj:shrink-0" aria-label="Close details" onClick={close}>
          <X />
        </Button>
      </header>
      <Change projection={p} row={row} details={details} comparing={comparing} />
      {p.rendererDetails && <RendererDetailSections sections={p.rendererDetails} id={id} />}
      <RuleViolations projection={p} row={row} className={section} />
      {evidence && details.evidence.length > 0 && (
        <Evidence
          evidence={details.evidence}
          more={details.moreEvidence}
          comparing={comparing}
          onOpen={onOpen}
          evidenceLink={evidenceLink}
          beforeLabel={beforeLabel}
        />
      )}
      {details.connections.length > 0 && <Connections details={details} onSelect={rowId => p.select(rowId)} />}
      {renderDetails && p.selection && <div className={cn('ph-details-slot', section)}>{renderDetails(p.selection, p)}</div>}
    </aside>
  )
}

/** Fields as a label and value per line; a changed one's value is before → after. */
function Fields({fields, label}: {fields: readonly FieldChange[]; label: string}) {
  return (
    <dl className={facts} aria-label={label}>
      {fields.map(field => (
        <div key={field.key} className="pj:contents" data-field={field.key}>
          <dt className="pj:text-muted-foreground">{field.name}</dt>
          <dd className="pj:min-w-0 pj:break-words">
            <Value before={field.before} after={field.after} />
          </dd>
        </div>
      ))}
    </dl>
  )
}

/** A value, or a change of one: the old struck through, an arrow, the new; read as "was …, now …". */
function Value({before, after}: {before?: string | undefined; after?: string | undefined}) {
  if (before === undefined || before === after) return after
  return (
    <>
      <del className="pj:text-removed pj:decoration-removed/50">
        <span className="pj:sr-only">was </span>
        {before}
      </del>
      {after !== undefined && (
        <>
          <span aria-hidden="true" className="pj:px-1 pj:text-muted-foreground">
            →
          </span>
          <ins className="pj:text-added pj:no-underline">
            <span className="pj:sr-only">, now </span>
            {after}
          </ins>
        </>
      )}
    </>
  )
}

/** What changed and the item's facts: the changed fields only, or once that nothing did and then its properties. */
function Change({
  projection: p,
  row,
  details,
  comparing,
}: {
  projection: ProjectionController
  row: Row
  details: RowDetails
  comparing: boolean
}) {
  const changed = comparing && details.parts.length > 0
  const {fields: shown, more} = changed || !comparing ? {fields: details.fields, more: details.moreFields} : rowProperties(p.subject, row)
  const apart = details.generated.length > 0 || details.varied.length > 0
  const {after} = rowItems(p.subject, row)
  const confidence = after[0]?.confidence
  const sure = confidence === undefined ? undefined : confidenceWords[confidence]
  return (
    <>
      {(changed || apart || details.tags.length > 0 || details.summary) && (
        <section className={cn('ph-detail-changes', section)}>
          {changed && <h4 className={heading}>Changed</h4>}
          {details.tags.length > 0 && <p className="pj:text-xs pj:text-muted-foreground">{details.tags.join(' · ')}</p>}
          {details.summary && (
            <p className="pj:text-muted-foreground">
              <Prose>{details.summary}</Prose>
            </p>
          )}
          <GeneratedList generated={details.generated} />
          {changed && details.fields.length > 0 && <Fields fields={details.fields} label="Changed fields" />}
          {changed && details.fields.length === 0 && details.varied.length === 0 && details.generated.length === 0 && (
            <p className="pj:text-muted-foreground">No field changed.</p>
          )}
          {changed && details.moreFields > 0 && <p className="pj:text-xs pj:text-muted-foreground">and {details.moreFields} more</p>}
          <VariedList varied={details.varied} />
        </section>
      )}
      {comparing && !changed && (
        <p className={cn('ph-detail-unchanged pj:text-muted-foreground', section)}>No changes in this comparison.</p>
      )}
      {!changed && shown.length > 0 && (
        <section className={cn('ph-detail-properties', section)}>
          <h4 className={heading}>Properties</h4>
          <Fields fields={shown} label="Properties" />
          {more > 0 && <p className="pj:text-xs pj:text-muted-foreground">and {more} more</p>}
        </section>
      )}
      {sure && <p className={cn('ph-detail-confidence pj:text-xs pj:text-muted-foreground', section)}>{sure}</p>}
    </>
  )
}
