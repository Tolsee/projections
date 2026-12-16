// A projection's structural verification as the host presents it: the violations of the extraction shown, as markers
// on the items their evidence names, as the rules each item breaks, and as what belongs to no one item. Pure: the
// controller derives it from the verification document an embedder passes (`ProjectionOptions.verification`).
import {
  exceptionFindings,
  rejectionAdvice,
  type ExceptionFinding,
  type Verification,
  type VerificationResult,
  type VerificationViolation,
} from '@githubnext/projections-schemas'
import {rowTitles, type Row, type ViewSubject} from './model.js'
import {sameSummaryFilter, type SummaryFilter} from './summary.js'
import {rowTargets, targetResolver, type ProjectionTarget, type TargetAnnotation} from './targets/target.js'

/** One violation of one rule, as the host shows it. */
export interface RuleViolation {
  rule: string
  description: string
  level: VerificationResult['level']
  /** What the rule's outcome means in CI: `fail`, `warn` or `pass` (a rule whose violations are all excepted). */
  enforcement: VerificationResult['enforcement']
  message: string
  /** An exception accepts it: it is drawn muted, with the exception's `reason`. */
  excepted: boolean
  reason?: string
  /** Which exception matched it without accepting it, and why, as a Markdown sentence. */
  rejected?: string
  evidence: {entities: readonly string[]; relationships: readonly string[]}
}

/** A rule that couldn't judge the extraction: `inconclusive` for want of complete data (`missing`), or an `error`. */
export interface UnjudgedRule {
  rule: string
  description: string
  outcome: 'inconclusive' | 'error'
  enforcement: VerificationResult['enforcement']
  missing: readonly string[]
  error?: string
}

/**
 * An exception the rules file records that no longer fits the extraction, which fails the rule though nothing violates
 * it: `stale` (it matches no violation), `moved` (it names items the extraction declares renamed, and
 * `projections enforce --record` moves it) or `loose` (its budget is above the violations it covers).
 */
export type ExceptionProblem = ExceptionFinding & {rule: string}

/** A verification document, read for the host's surfaces. */
export interface VerificationView {
  document: Verification
  /** The document's enforcement: `fail` when any rule fails, `warn` when any warns, else `pass`. */
  enforcement: Verification['enforcement']
  /** Violations no exception accepts. */
  violations: number
  /** Violations an exception accepts. */
  excepted: number
  /** Violations that don't belong to a single item: a cycle through several, a disagreement among them, or none named. */
  documentViolations: readonly RuleViolation[]
  /** The other violations, each once, unexcepted first: those of the items their evidence names. */
  itemViolations: readonly RuleViolation[]
  unjudged: readonly UnjudgedRule[]
  /** Exceptions to update with `projections enforce --record`. */
  exceptionProblems: readonly ExceptionProblem[]
  /** Why the exceptions weren't judged, when they were recorded against another extractor or identity version. */
  exceptionsOutdated?: string
  /** The violations whose evidence names each item, by `itemKey`, unexcepted first. */
  byItem: ReadonlyMap<string, readonly RuleViolation[]>
}

/** The key of an extraction item in `VerificationView.byItem`. */
export const itemKey = (kind: ProjectionTarget['kind'], id: string) => `${kind}\u0000${id}`

/** `1 rule violation`, `2 rule violations`. */
export function violationsText(count: number): string {
  return `${count.toLocaleString()} rule ${count === 1 ? 'violation' : 'violations'}`
}

/** `1 excepted rule violation`, `2 excepted rule violations`. */
export function exceptedText(count: number): string {
  return `${count.toLocaleString()} excepted rule ${count === 1 ? 'violation' : 'violations'}`
}

const rules = (count: number) => `${count.toLocaleString()} ${count === 1 ? 'rule' : 'rules'}`

/** The rules that couldn't judge the extraction, in words: `1 rule inconclusive`, or `2 rules not judged` with an error among them. */
function unjudgedText(unjudged: readonly UnjudgedRule[]): string {
  return `${rules(unjudged.length)} ${unjudged.every(rule => rule.outcome === 'inconclusive') ? 'inconclusive' : 'not judged'}`
}

/** `1 exception to update`, `2 exceptions to update`. */
function exceptionsText(count: number): string {
  return `${count.toLocaleString()} ${count === 1 ? 'exception' : 'exceptions'} to update`
}

const outdatedText = 'exceptions need re-recording'
/** `outdatedText` as it starts a sentence, written out. */
const outdatedStart = 'Exceptions need re-recording'

/** Whether nothing the verification found keeps its rules from passing. */
export function verificationPasses(view: VerificationView): boolean {
  return view.enforcement === 'pass' && view.violations === 0 && view.unjudged.length === 0 && view.exceptionProblems.length === 0
}

/** Whether exceptions recorded against another extractor or identity version keep the rules from passing. */
const outdated = (view: VerificationView) => view.exceptionsOutdated !== undefined && view.enforcement !== 'pass'

/** The rules' standing when nothing more particular says it: `Rules pass`, `Rules warn`, `Rules fail`. */
const standingText = (view: VerificationView) => `Rules ${view.enforcement}`

/**
 * The verification in a few words, for the summary bar where no item breaks a rule: its unexcepted violations, else
 * the rules it couldn't judge, else its exceptions to update, else whether the rules pass.
 */
export function verificationStatus(view: VerificationView): string {
  if (view.violations > 0) return violationsText(view.violations)
  if (view.unjudged.length > 0) return unjudgedText(view.unjudged)
  if (view.exceptionProblems.length > 0) return exceptionsText(view.exceptionProblems.length)
  if (outdated(view)) return outdatedStart
  return standingText(view)
}

/**
 * Everything the verification found, as one sentence: `2 rule violations, 1 excepted, 1 rule inconclusive.`, or
 * `Every rule passes, with 1 excepted rule violation.`
 */
export function verificationSentence(view: VerificationView): string {
  if (verificationPasses(view)) {
    return `Every rule passes${view.excepted > 0 ? `, with ${exceptedText(view.excepted)}` : ''}.`
  }
  // Each part but the outdated exceptions starts with its count, so only they need a sentence's first word.
  const counted = [
    ...(view.violations > 0 ? [violationsText(view.violations)] : []),
    ...(view.excepted > 0 ? [`${view.excepted.toLocaleString()} excepted`] : []),
    ...(view.unjudged.length > 0 ? [unjudgedText(view.unjudged)] : []),
    ...(view.exceptionProblems.length > 0 ? [exceptionsText(view.exceptionProblems.length)] : []),
  ]
  const parts = [...counted, ...(outdated(view) ? [counted.length ? outdatedText : outdatedStart] : [])]
  return `${parts.join(', ') || standingText(view)}.`
}

/** What a document's or a rule's enforcement means, in words. */
export const enforcementWords: Record<VerificationResult['enforcement'], string> = {
  fail: 'Fails',
  warn: 'Warns',
  pass: 'Passes',
}

/** An ID, pointer or command as Markdown code. */
export const markdownCode = (text: string) => `\`${text}\``

function ruleViolation(result: VerificationResult, violation: VerificationViolation): RuleViolation {
  const rejected = rejectionAdvice(violation, markdownCode)
  return {
    rule: result.rule,
    description: result.description,
    level: result.level,
    enforcement: result.enforcement,
    message: violation.message,
    excepted: violation.exception !== undefined,
    ...(violation.reason ? {reason: violation.reason} : {}),
    ...(rejected ? {rejected} : {}),
    evidence: {entities: violation.evidence.entities, relationships: violation.evidence.relationships},
  }
}

/**
 * Whether a violation belongs to no single item: a dependency cycle through several entities, a field several
 * entities disagree on, or one whose evidence names nothing. Its evidence's items are still marked.
 */
function wholeDocument(result: VerificationResult, violation: VerificationViolation): boolean {
  if (result.body === 'same-value') return true
  if (result.body === 'no-cycles' && (violation.members?.length ?? 0) > 1) return true
  return !violation.evidence.entities.length && !violation.evidence.relationships.length
}

/** A rule's stale, moved and loose exceptions. */
function ruleExceptionProblems(result: VerificationResult): ExceptionProblem[] {
  return exceptionFindings(result).map(finding => ({rule: result.rule, ...finding}))
}

const unexceptedFirst = (a: RuleViolation, b: RuleViolation) => Number(a.excepted) - Number(b.excepted)

/** Reads a verification document for the host's surfaces. */
export function verificationView(document: Verification): VerificationView {
  const byItem = new Map<string, RuleViolation[]>()
  const documentViolations: RuleViolation[] = []
  const itemViolations: RuleViolation[] = []
  const unjudged: UnjudgedRule[] = []
  const exceptionProblems: ExceptionProblem[] = []
  let violations = 0
  let excepted = 0
  for (const result of document.results) {
    if (result.outcome === 'inconclusive' || result.outcome === 'error') {
      unjudged.push({
        rule: result.rule,
        description: result.description,
        outcome: result.outcome,
        enforcement: result.enforcement,
        missing: result.missing ?? [],
        ...(result.error ? {error: result.error} : {}),
      })
    }
    exceptionProblems.push(...ruleExceptionProblems(result))
    for (const violation of result.violations) {
      const shown = ruleViolation(result, violation)
      if (shown.excepted) excepted += 1
      else violations += 1
      if (wholeDocument(result, violation)) documentViolations.push(shown)
      else itemViolations.push(shown)
      const keys = [
        ...shown.evidence.entities.map(id => itemKey('entity', id)),
        ...shown.evidence.relationships.map(id => itemKey('relationship', id)),
      ]
      for (const key of new Set(keys)) {
        const list = byItem.get(key)
        if (list) list.push(shown)
        else byItem.set(key, [shown])
      }
    }
  }
  for (const [key, list] of byItem) byItem.set(key, list.toSorted(unexceptedFirst))
  return {
    document,
    enforcement: document.enforcement,
    violations,
    excepted,
    documentViolations: documentViolations.toSorted(unexceptedFirst),
    itemViolations: itemViolations.toSorted(unexceptedFirst),
    unjudged,
    exceptionProblems,
    ...(document.exceptions.current
      ? {}
      : {
          exceptionsOutdated:
            document.exceptions.message ??
            'The exceptions were recorded against another extractor or identity version: record them again (projections enforce --record).',
        }),
    byItem,
  }
}

/**
 * The verification's markers: one on each item an unexcepted violation's evidence names, in the `attention` tone and
 * counting them, and a `subtle` one on each item only excepted violations name. Each is a `diamond`, so a rule
 * violation stands apart from an embedder's round markers. They mark the extraction shown, a comparison's `after`.
 */
export function verificationAnnotations(view: VerificationView): TargetAnnotation[] {
  return [...view.byItem].map(([key, list]) => {
    const kind: ProjectionTarget['kind'] = key.startsWith(itemKey('entity', '')) ? 'entity' : 'relationship'
    const id = key.slice(key.indexOf('\u0000') + 1)
    const unexcepted = list.filter(item => !item.excepted).length
    const target: ProjectionTarget = {kind, id, side: 'after'}
    return unexcepted > 0
      ? {target, count: unexcepted, label: violationsText(unexcepted), tone: 'attention', shape: 'diamond'}
      : {target, count: list.length, label: exceptedText(list.length), tone: 'subtle', shape: 'diamond'}
  })
}

/** The violations of the items a row presents in the extraction shown, each once, unexcepted first. */
export function rowViolations(view: VerificationView | undefined, row: Row, subject: ViewSubject): RuleViolation[] {
  if (!view) return []
  const found = new Set<RuleViolation>()
  for (const target of rowTargets(row, subject)) {
    if (target.side !== 'after') continue
    for (const violation of view.byItem.get(itemKey(target.kind, target.id)) ?? []) found.add(violation)
  }
  return [...found].toSorted(unexceptedFirst)
}

/** An item a violation names, as the verification panel offers to show it: its target, its row and its name. */
export interface ViolationItem {
  target: ProjectionTarget
  rowId: string
  label: string
}

/**
 * The items each violation names that the view presents, each once, to show from the verification panel: its
 * entities, else its relationships, each named by `rowTitles`. The indexes are built once, for every violation listed.
 */
export function violationItemsOf(subject: ViewSubject, rows: readonly Row[]): (violation: RuleViolation) => ViolationItem[] {
  const resolve = targetResolver(subject, rows)
  const rowById = new Map(rows.map(row => [row.id, row]))
  const title = rowTitles(subject)
  return violation => {
    const {entities, relationships} = violation.evidence
    const named: ProjectionTarget[] = entities.length
      ? entities.map(id => ({kind: 'entity', id, side: 'after'}))
      : relationships.map(id => ({kind: 'relationship', id, side: 'after'}))
    const items = new Map<string, ViolationItem>()
    for (const target of named) {
      const resolution = resolve(target)
      const row = resolution.status === 'present' ? rowById.get(resolution.rowId) : undefined
      if (row && !items.has(row.id)) items.set(row.id, {target, rowId: row.id, label: title(row)})
    }
    return [...items.values()]
  }
}

/** The summary bar's violations filter: only the items an unexcepted violation names (`resolveSummaryFilter`). */
export const violationsFilter: SummaryFilter = {kinds: [], violations: true}

/**
 * The filter rows are kept by: the violations filter as the rows it keeps (`violating`, by row ID), none without a
 * verification; any other as it is.
 */
export function resolveSummaryFilter(
  filter: SummaryFilter | null,
  view: VerificationView | undefined,
  violating: readonly string[],
): SummaryFilter | null {
  if (!filter?.violations) return filter
  return view ? {kinds: [], ids: [...violating], violations: true} : null
}

/** A violation's standing in words, so it never rests on its muted colour alone: excepted, advisory or required. */
export function violationStanding(violation: RuleViolation): string {
  if (violation.excepted) return 'Excepted'
  return violation.level === 'advisory' ? 'Advisory' : 'Required'
}

/** An exception that no longer fits the extraction, in a word. */
export const exceptionProblemWords: Record<ExceptionProblem['problem'], string> = {stale: 'Stale', moved: 'Moved', loose: 'Loose'}

/** Whether a verification's figure shows its violations toggle (with violating items, or while its filter is on), and whether it is pressed. */
export function verificationToggle(filter: SummaryFilter | null | undefined, violating: number): {pressed: boolean; filterable: boolean} {
  const pressed = sameSummaryFilter(filter, violationsFilter)
  return {pressed, filterable: violating > 0 || pressed}
}

/**
 * What a verification's figure shows, for a summary bar's sizing key (`useSummaryFit`): the bar measures again
 * whenever it changes, whether the toggle appears, presses or the status reads differently. `toggle` is read only
 * with a verification, as a bar without one needn't know its items.
 */
export function verificationFigureKey(view: VerificationView | undefined, toggle: () => {pressed: boolean; filterable: boolean}): string {
  if (!view) return ''
  const {pressed, filterable} = toggle()
  return [filterable ? violationsText(view.violations) : verificationStatus(view), filterable, pressed, verificationPasses(view)].join('/')
}
