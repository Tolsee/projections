import {useId, useMemo, useRef, useState, type ReactNode} from 'react'
import {exceptionAdvice} from '@githubnext/projections-schemas'
import {keyed} from '@githubnext/projections-renderer-sdk/presentation'
import {
  enforcementWords,
  exceptionProblemWords,
  markdownCode,
  rowTitles,
  verificationPasses,
  verificationSentence,
  verificationStatus,
  verificationToggle,
  violationItemsOf,
  violationStanding,
  violationsFilter,
  violationsText,
  type ExceptionProblem,
  type ProjectionController,
  type Row,
  type RuleViolation,
  type UnjudgedRule,
  type VerificationView,
  type ViolationItem,
} from '@githubnext/projections-host'
import {uiCodicons} from './codicons.js'
import {Overlay} from './overlay/overlay.js'
import {Prose} from './prose.js'

/**
 * A violation's codicon, as Problems draws its severity: a required rule's the error, an advisory rule's the warning,
 * and an excepted one's the slashed circle, since its exception accepts it.
 */
function standingCodicon(violation: RuleViolation): string {
  if (violation.excepted) return uiCodicons.excepted
  return violation.level === 'advisory' ? uiCodicons.advisory : uiCodicons.required
}

/** Showing a violation's items from a list (`ViolationList`): which they are, and what showing one does. */
export interface ViolationShowing {
  items: (violation: RuleViolation) => readonly ViolationItem[]
  onShow: (item: ViolationItem) => void
}

/** The items a violation names, each a button that shows it (selects it, opening its details). */
function ViolationItems({violation, showing}: {violation: RuleViolation; showing: ViolationShowing}) {
  const items = showing.items(violation)
  if (!items.length) return null
  return (
    <span className="phv-violation-items">
      {items.map(item => (
        <button
          key={item.rowId}
          type="button"
          className="phv-violation-item"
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
 * Rule violations, each its rule, its standing (in words and as Problems' severity codicon, so required and advisory
 * stay apart) and its message; an excepted one muted, with its exception's reason; with `showing`, the items it names.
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
    <ul className="phv-rule-violations" aria-label={label}>
      {keyed(violations, violation => `${violation.rule}:${violation.message}`).map(([key, violation]) => (
        <li
          key={key}
          className="phv-rule-violation"
          data-rule={violation.rule}
          data-level={violation.level}
          data-excepted={violation.excepted || undefined}
        >
          <span className="phv-rule-line">
            <span className={`codicon codicon-${standingCodicon(violation)}`} aria-hidden="true" />
            <code className="phv-code">{violation.rule}</code>
            <span className="phv-rule-standing">{violationStanding(violation)}</span>
          </span>
          <span className="phv-rule-text">
            <Prose>{violation.message}</Prose>
          </span>
          {violation.excepted && violation.reason && <span className="phv-rule-text">Reason: {violation.reason}</span>}
          {violation.rejected && (
            <span className="phv-rule-text">
              <Prose>{violation.rejected}</Prose>
            </span>
          )}
          {showing && <ViolationItems violation={violation} showing={showing} />}
        </li>
      ))}
    </ul>
  )
}

/** The rules a row's items break, as a detail section; nothing when it breaks none. */
export function RuleViolations({projection: p, row}: {projection: ProjectionController; row: Row}) {
  const id = useId()
  const violations = p.violationsFor(row.id)
  if (!violations.length) return null
  return (
    <section className="phv-detail-section phv-details-rules" aria-labelledby={id} data-rule-violations={violations.length}>
      <h4 id={id} className="phv-detail-heading">
        Structural rules it breaks
      </h4>
      <ViolationList violations={violations} label={`Rules ${rowTitles(p.subject)(row)} breaks`} />
    </section>
  )
}

/** A part of the verification's panel, with its heading. */
function PanelSection({heading, data, children}: {heading: string; data: string; children: ReactNode}) {
  const id = useId()
  return (
    <section className="phv-widget-section" aria-labelledby={id} {...{[`data-${data}`]: ''}}>
      <h4 id={id} className="phv-detail-heading">
        {heading}
      </h4>
      {children}
    </section>
  )
}

/** What an unjudged rule lacked, in words. */
function UnjudgedItem({rule}: {rule: UnjudgedRule}) {
  return (
    <li className="phv-rule-violation" data-rule={rule.rule} data-outcome={rule.outcome}>
      <span className="phv-rule-line">
        <code className="phv-code">{rule.rule}</code>
        <span className="phv-rule-standing">{rule.outcome === 'inconclusive' ? 'Inconclusive' : 'Error'}</span>
      </span>
      {rule.error && <span className="phv-rule-text">{rule.error}</span>}
      {rule.missing.length > 0 && (
        <span className="phv-rule-text">
          Not declared complete: <Prose>{rule.missing.map(missing => `\`${missing}\``).join(', ')}</Prose>
        </span>
      )}
      {!rule.error && !rule.missing.length && <span className="phv-rule-text phv-muted">{rule.description}</span>}
    </li>
  )
}

/** What to do about an exception that no longer fits the extraction, in words. */
function ExceptionItem({problem}: {problem: ExceptionProblem}) {
  return (
    <li className="phv-rule-violation" data-rule={problem.rule} data-exception={problem.problem}>
      <span className="phv-rule-line">
        <code className="phv-code">{problem.rule}</code>
        <span className="phv-rule-standing">{exceptionProblemWords[problem.problem]}</span>
      </span>
      <span className="phv-rule-text">
        <Prose>{exceptionAdvice(problem, markdownCode)}</Prose>
      </span>
    </li>
  )
}

/**
 * The verification as a whole, the Inspector's panel in VS Code's widget: its enforcement and counts in words, every
 * violation (those of items first, each with the items it names to show with `showing`, then those of several), the
 * rules that couldn't judge the extraction, and the exceptions to update.
 */
export function VerificationPanel({verification: v, showing}: {verification: VerificationView; showing?: ViolationShowing | undefined}) {
  return (
    <div className="phv-verification" data-enforcement={v.enforcement}>
      <div className="phv-verification-heading">
        <p className="phv-widget-title">Structural rules: {enforcementWords[v.enforcement]}</p>
        <p className="phv-muted">{verificationSentence(v)}</p>
      </div>
      {v.itemViolations.length > 0 && (
        <PanelSection heading="Violations" data="item-violations">
          <ViolationList violations={v.itemViolations} label="Violations" showing={showing} />
        </PanelSection>
      )}
      {v.documentViolations.length > 0 && (
        <PanelSection heading="Across several items" data="document-violations">
          <ViolationList violations={v.documentViolations} label="Violations across several items" showing={showing} />
        </PanelSection>
      )}
      {v.unjudged.length > 0 && (
        <PanelSection heading="Not judged" data="unjudged">
          <ul className="phv-rule-violations">
            {v.unjudged.map(rule => (
              <UnjudgedItem key={rule.rule} rule={rule} />
            ))}
          </ul>
        </PanelSection>
      )}
      {(v.exceptionProblems.length > 0 || v.exceptionsOutdated !== undefined) && (
        <PanelSection heading="Exceptions" data="exceptions">
          {v.exceptionsOutdated !== undefined && (
            <p className="phv-rule-text" data-exceptions-outdated="">
              <Prose>{v.exceptionsOutdated}</Prose>
            </p>
          )}
          {v.exceptionProblems.length > 0 && (
            <ul className="phv-rule-violations">
              {keyed(v.exceptionProblems, problem => problem.exception).map(([key, problem]) => (
                <ExceptionItem key={key} problem={problem} />
              ))}
            </ul>
          )}
        </PanelSection>
      )}
    </div>
  )
}

const noItems = (): ViolationItem[] => []

/**
 * The verification's figure at the summary bar's end, as the Inspector's: "2 rule violations", a toggle that shows only
 * the items that break a rule, and beside it a button that opens the whole verification (`VerificationPanel`) in an
 * editor widget. Without violating items, that button alone says how the rules stand ("Rules pass", "1 rule
 * inconclusive"), unless the toggle is on: then it stays, pressed, so the filter can be turned off.
 */
export function VerificationFigure({projection: p}: {projection: ProjectionController}) {
  const [open, setOpen] = useState(false)
  const anchor = useRef<HTMLButtonElement>(null)
  // The panel's items, indexed once while it is open (`violationItemsOf`).
  const items = useMemo(() => (open ? violationItemsOf(p.subject, p.rows) : noItems), [open, p.subject, p.rows])
  const v = p.verification
  if (!v) return null
  const {pressed, filterable} = verificationToggle(p.summaryFilter, p.violatingRows.length)
  const status = verificationStatus(v)
  // Showing an item from the panel selects it and opens its details, and closes the panel so they aren't covered.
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
  const passes = verificationPasses(v)
  return (
    <span data-summary-fixed="" data-verification={v.enforcement} className="phv-summary-fixed phv-verification-figure">
      {filterable && (
        <button
          type="button"
          className="phv-summary-button phv-violations-toggle"
          aria-pressed={pressed}
          title={pressed ? 'Show every item' : 'Show only the items that break a structural rule'}
          data-violations={v.violations}
          onClick={() => p.setSummaryFilter(pressed ? null : violationsFilter)}
        >
          <span className={`codicon codicon-${uiCodicons.violations}`} aria-hidden="true" />
          <span className="phv-cap">{violationsText(v.violations)}</span>
        </button>
      )}
      <button
        ref={anchor}
        type="button"
        className="phv-summary-button phv-verification-open"
        aria-label={filterable ? 'Structural rules' : `Structural rules: ${status}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        title="Structural rules"
        data-passes={passes || undefined}
        onClick={() => setOpen(!open)}
      >
        {filterable ? (
          <span className={`codicon codicon-${uiCodicons.rules}`} aria-hidden="true" />
        ) : (
          <>
            <span className={`codicon codicon-${passes ? uiCodicons.verified : uiCodicons.violations}`} aria-hidden="true" />
            <span className="phv-cap">{status}</span>
          </>
        )}
      </button>
      <Overlay
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        placement="below-end"
        role="dialog"
        label="Structural rules"
        className="phv-widget phv-verification-popover"
      >
        <VerificationPanel verification={v} showing={showing} />
      </Overlay>
    </span>
  )
}
