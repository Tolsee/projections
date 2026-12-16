import {useId, useMemo, useState} from 'react'
import {exceptionAdvice} from '@githubnext/projections-schemas'
import {ListChecks, ShieldAlert, ShieldCheck} from 'lucide-react'
import {keyed} from '@githubnext/projections-renderer-sdk/presentation'
import type {ProjectionController} from '../projection.js'
import {rowTitles, type Row} from '../model.js'
import {
  enforcementWords,
  exceptionProblemWords,
  markdownCode,
  verificationFigureKey,
  verificationPasses,
  verificationSentence,
  verificationStatus,
  verificationToggle,
  violationItemsOf,
  violationStanding,
  violationsFilter,
  violationsText,
  type ExceptionProblem,
  type RuleViolation,
  type UnjudgedRule,
  type VerificationView,
  type ViolationItem,
} from '../verification.js'
import {Popover, PopoverContent, PopoverTrigger} from './components/popover.js'
import {Prose} from './prose.js'
import {cn} from './lib/utils.js'
import {figureButton} from './summary-button.js'

const subheading = 'pj:text-xs pj:font-semibold pj:text-muted-foreground'

/** Showing a violation's items from a list of violations (`ViolationList`): which they are, and what showing one does. */
export interface ViolationShowing {
  items: (violation: RuleViolation) => readonly ViolationItem[]
  onShow: (item: ViolationItem) => void
}

/** The items a violation names, each a button that shows it (selects it, opening its details). */
function ViolationItems({violation, showing}: {violation: RuleViolation; showing: ViolationShowing}) {
  const items = showing.items(violation)
  if (!items.length) return null
  return (
    <span className="ph-violation-items pj:flex pj:min-w-0 pj:flex-wrap pj:gap-1">
      {items.map(item => (
        <button
          key={item.rowId}
          type="button"
          className="pj:max-w-full pj:truncate pj:rounded-sm pj:border pj:border-border pj:px-1.5 pj:py-0.5 pj:font-mono pj:text-[11px] pj:text-foreground pj:transition-colors pj:hover:bg-muted pj:focus-visible:outline-hidden pj:focus-visible:ring-1 pj:focus-visible:ring-ring"
          aria-label={`Show ${item.label}`}
          title={`Show ${item.label}`}
          data-violation-item={item.rowId}
          onClick={() => showing.onShow(item)}
        >
          {item.label}
        </button>
      ))}
    </span>
  )
}

/**
 * Rule violations, each its rule, its standing and its message; an excepted one muted, with its exception's reason;
 * with `showing`, the items it names, each shown on request.
 */
export function ViolationList({
  violations,
  label,
  showing,
}: {
  violations: readonly RuleViolation[]
  label: string
  showing?: ViolationShowing | undefined
}) {
  return (
    <ul className="ph-rule-violations pj:flex pj:min-w-0 pj:flex-col pj:gap-2 pj:text-xs" aria-label={label}>
      {keyed(violations, violation => `${violation.rule}:${violation.message}`).map(([key, violation]) => (
        <li
          key={key}
          className={cn('pj:flex pj:min-w-0 pj:flex-col pj:gap-0.5', violation.excepted && 'pj:text-muted-foreground')}
          data-rule={violation.rule}
          data-excepted={violation.excepted || undefined}
        >
          <span className="pj:flex pj:min-w-0 pj:flex-wrap pj:items-baseline pj:gap-x-1.5">
            <code className="pj:break-all pj:font-mono pj:font-medium">{violation.rule}</code>
            <span className="pj:text-[11px] pj:text-muted-foreground">{violationStanding(violation)}</span>
          </span>
          <span className="pj:break-words">
            <Prose>{violation.message}</Prose>
          </span>
          {violation.excepted && violation.reason && <span className="pj:break-words">Reason: {violation.reason}</span>}
          {violation.rejected && (
            <span className="pj:break-words">
              <Prose>{violation.rejected}</Prose>
            </span>
          )}
          {showing && <ViolationItems violation={violation} showing={showing} />}
        </li>
      ))}
    </ul>
  )
}

/** The rules a row's items break, for its details; nothing when it breaks none. */
export function RuleViolations({projection: p, row, className}: {projection: ProjectionController; row: Row; className?: string}) {
  const id = useId()
  const violations = p.violationsFor(row.id)
  if (!violations.length) return null
  return (
    <section className={cn('ph-details-rules', className)} aria-labelledby={id} data-rule-violations={violations.length}>
      <h4 id={id} className={subheading}>
        Structural rules it breaks
      </h4>
      <ViolationList violations={violations} label={`Rules ${rowTitles(p.subject)(row)} breaks`} />
    </section>
  )
}

/** What an unjudged rule lacked, in words. */
function UnjudgedItem({rule}: {rule: UnjudgedRule}) {
  return (
    <li className="pj:flex pj:min-w-0 pj:flex-col pj:gap-0.5" data-rule={rule.rule} data-outcome={rule.outcome}>
      <span className="pj:flex pj:min-w-0 pj:flex-wrap pj:items-baseline pj:gap-x-1.5">
        <code className="pj:break-all pj:font-mono pj:font-medium">{rule.rule}</code>
        <span className="pj:text-[11px] pj:text-muted-foreground">{rule.outcome === 'inconclusive' ? 'Inconclusive' : 'Error'}</span>
      </span>
      {rule.error && <span className="pj:break-words">{rule.error}</span>}
      {rule.missing.length > 0 && (
        <span className="pj:break-words">
          Not declared complete: <Prose>{rule.missing.map(missing => `\`${missing}\``).join(', ')}</Prose>
        </span>
      )}
      {!rule.error && !rule.missing.length && <span className="pj:break-words pj:text-muted-foreground">{rule.description}</span>}
    </li>
  )
}

/** What to do about an exception that no longer fits the extraction, in words. */
function ExceptionItem({problem}: {problem: ExceptionProblem}) {
  const what = exceptionAdvice(problem, markdownCode)
  return (
    <li className="pj:flex pj:min-w-0 pj:flex-col pj:gap-0.5" data-rule={problem.rule} data-exception={problem.problem}>
      <span className="pj:flex pj:min-w-0 pj:flex-wrap pj:items-baseline pj:gap-x-1.5">
        <code className="pj:break-all pj:font-mono pj:font-medium">{problem.rule}</code>
        <span className="pj:text-[11px] pj:text-muted-foreground">{exceptionProblemWords[problem.problem]}</span>
      </span>
      <span className="pj:break-words">
        <Prose>{what}</Prose>
      </span>
    </li>
  )
}

/** The exceptions to update, and why they weren't judged when recorded against another extractor or identity version. */
function ExceptionsSection({verification: v}: {verification: VerificationView}) {
  const id = useId()
  if (!v.exceptionProblems.length && v.exceptionsOutdated === undefined) return null
  return (
    <section aria-labelledby={id} className="pj:flex pj:flex-col pj:gap-1.5" data-exceptions="">
      <h4 id={id} className={subheading}>
        Exceptions
      </h4>
      {v.exceptionsOutdated !== undefined && (
        <p className="pj:break-words" data-exceptions-outdated="">
          <Prose>{v.exceptionsOutdated}</Prose>
        </p>
      )}
      {v.exceptionProblems.length > 0 && (
        <ul className="pj:flex pj:min-w-0 pj:flex-col pj:gap-2">
          {keyed(v.exceptionProblems, problem => problem.exception).map(([key, problem]) => (
            <ExceptionItem key={key} problem={problem} />
          ))}
        </ul>
      )}
    </section>
  )
}

/**
 * The verification as a whole: its enforcement and counts in words, every violation with its rule and message (those
 * of items first, each with the items it names to show with `showing`, then those that belong to no single item: a
 * cycle through several, a disagreement among them), the rules that couldn't judge the extraction, with what they
 * lacked, and the exceptions to update.
 */
export function VerificationPanel({verification: v, showing}: {verification: VerificationView; showing?: ViolationShowing | undefined}) {
  const itemsId = useId()
  const documentId = useId()
  const unjudgedId = useId()
  return (
    <div className="ph-verification pj:flex pj:max-w-80 pj:min-w-0 pj:flex-col pj:gap-3 pj:p-2 pj:text-xs" data-enforcement={v.enforcement}>
      <div className="pj:flex pj:flex-col pj:gap-0.5">
        <p className="pj:font-semibold pj:text-foreground">Structural rules: {enforcementWords[v.enforcement]}</p>
        <p className="pj:text-muted-foreground">{verificationSentence(v)}</p>
      </div>
      {v.itemViolations.length > 0 && (
        <section aria-labelledby={itemsId} className="pj:flex pj:flex-col pj:gap-1.5" data-item-violations="">
          <h4 id={itemsId} className={subheading}>
            Violations
          </h4>
          <ViolationList violations={v.itemViolations} label="Violations" showing={showing} />
        </section>
      )}
      {v.documentViolations.length > 0 && (
        <section aria-labelledby={documentId} className="pj:flex pj:flex-col pj:gap-1.5" data-document-violations="">
          <h4 id={documentId} className={subheading}>
            Across several items
          </h4>
          <ViolationList violations={v.documentViolations} label="Violations across several items" showing={showing} />
        </section>
      )}
      {v.unjudged.length > 0 && (
        <section aria-labelledby={unjudgedId} className="pj:flex pj:flex-col pj:gap-1.5" data-unjudged="">
          <h4 id={unjudgedId} className={subheading}>
            Not judged
          </h4>
          <ul className="pj:flex pj:min-w-0 pj:flex-col pj:gap-2">
            {v.unjudged.map(rule => (
              <UnjudgedItem key={rule.rule} rule={rule} />
            ))}
          </ul>
        </section>
      )}
      <ExceptionsSection verification={v} />
    </div>
  )
}

const noItems = (): ViolationItem[] => []

/** Whether the figure shows the violations toggle: with violating items, or while its filter is on. */
const figureShown = (p: ProjectionController) => verificationToggle(p.summaryFilter, p.violatingRows.length)

/** What the verification's figure shows, for the summary bar's sizing key (`useSummaryFit`). */
export function verificationFitKey(p: ProjectionController): string {
  return verificationFigureKey(p.verification, () => figureShown(p))
}

/**
 * The verification's figure at the summary bar's end: "2 rule violations", a toggle that shows only the items that
 * break a rule, and beside it a button that opens the whole verification (`VerificationPanel`). Without violating
 * items, that button alone says how the rules stand ("Rules pass", "1 rule inconclusive"), unless the toggle is on:
 * then it stays, pressed, so the filter can be turned off.
 */
export function VerificationFigure({projection: p}: {projection: ProjectionController}) {
  const [open, setOpen] = useState(false)
  // The panel's items, indexed once while it is open (`violationItemsOf`).
  const items = useMemo(() => (open ? violationItemsOf(p.subject, p.rows) : noItems), [open, p.subject, p.rows])
  const v = p.verification
  if (!v) return null
  const {pressed, filterable} = figureShown(p)
  const status = verificationStatus(v)
  // Showing an item from the panel selects it and opens its details, even if closed on it before, and closes the panel
  // so they aren't covered. Where nothing can be selected, the panel offers none.
  const showing: ViolationShowing | undefined = p.selectable
    ? {
        items,
        onShow: item => {
          setOpen(false)
          p.selectTarget(item.target)
          p.revealDetails()
        },
      }
    : undefined
  return (
    <span data-summary-fixed="" data-verification={v.enforcement} className="pj:flex pj:shrink-0 pj:items-center">
      {filterable && (
        <button
          type="button"
          className={cn(figureButton, 'ph-violations-toggle pj:gap-1 pj:[&_svg]:size-3 pj:[&_svg]:shrink-0')}
          aria-pressed={pressed}
          title={pressed ? 'Show every item' : 'Show only the items that break a structural rule'}
          data-violations={v.violations}
          onClick={() => p.setSummaryFilter(pressed ? null : violationsFilter)}
        >
          <ShieldAlert aria-hidden="true" />
          <span className="ph-cap">{violationsText(v.violations)}</span>
        </button>
      )}
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>
          <button
            type="button"
            className={cn(figureButton, 'ph-verification-open pj:gap-1 pj:[&_svg]:size-3 pj:[&_svg]:shrink-0')}
            aria-label={filterable ? 'Structural rules' : `Structural rules: ${status}`}
            title="Structural rules"
          >
            {filterable ? (
              <ListChecks aria-hidden="true" />
            ) : (
              <>
                {verificationPasses(v) ? <ShieldCheck aria-hidden="true" /> : <ShieldAlert aria-hidden="true" />}
                <span className="ph-cap">{status}</span>
              </>
            )}
          </button>
        </PopoverTrigger>
        <PopoverContent
          side="top"
          align="end"
          collisionPadding={8}
          aria-label="Structural rules"
          className="ph-verification-popover pj:max-h-(--radix-popover-content-available-height) pj:w-auto pj:max-w-[calc(100vw-1rem)] pj:overflow-y-auto pj:p-1"
        >
          <VerificationPanel verification={v} showing={showing} />
        </PopoverContent>
      </Popover>
    </span>
  )
}
