/*
 * The Testing view's tree, without VS Code: one item per projection, whose children are its checks (`projections
 * check`'s steps: definition valid, extraction, determinism, scope, the renderer's, and its structural rules), its
 * comparator tests and its rule tests, one per case at its line in the `comparator.test.yaml` or `rules.test.yaml`
 * (so the editor's gutter runs it), and with rule tests the check that every rule fires and has a conforming witness;
 * comparator test files no projection uses are items of their own. And a check run's steps as outcomes. Nothing here imports VS Code, so it is unit tested on
 * its own; `testing.ts` applies it to the TestController.
 */
import type {CheckStep} from '@githubnext/projections-schemas'
import type {ListedFile} from './comparator-tests/wire.js'
import {checkStatusRank} from './constants.ts'
import {rulesSteps} from './rules-problems-model.ts'

/** A step of `projections check`, as the `check` tool reports it: the CLI's step, without its details. */
export type CheckStepSummary = Pick<CheckStep, 'id' | 'title' | 'status'> & Partial<Pick<CheckStep, 'message'>>

/** What a step's ID is called in the Testing view (several renderer steps are one item). */
const checkNames: Record<string, string> = {
  definition: 'Definition valid',
  extract: 'Extraction',
  determinism: 'Determinism',
  scope: 'Scope',
  compare: 'Comparison with HEAD',
  parity: 'Parity with CI',
  'comparator-tests': 'Comparator tests',
  renderer: 'Renderer checks',
  'rule-tests': 'Rule tests',
  rules: 'Rules',
}

/** The item standing for a rule tests file's check that every rule fires and has a conforming witness. */
export const coverageLabel = 'Every rule fires and has a conforming witness'

/** The steps a check reports that one item stands for: the renderer's bundle, diff mode, drawing and image. */
const checkGroups: Record<string, string> = {renderer: 'renderer', diff: 'renderer', render: 'renderer', png: 'renderer'}

/** The checks every projection lists before it has run: definition valid, extraction, determinism, scope, renderer. */
export const defaultChecks = ['definition', 'extract', 'determinism', 'scope', 'renderer']

/** The item a check step reports on: its group's ID. */
export function checkItem(step: string): string {
  return checkGroups[step] ?? step
}

export interface TestNode {
  /** Unique among its siblings: `projection:<id>`, `check:<step>`, `case:<path>#<case>`, `coverage:<path>`, `file:<path>`. */
  id: string
  label: string
  kind: 'projection' | 'check' | 'case' | 'coverage' | 'file'
  projection?: string
  check?: string
  /** A test file's (or a case's file's) repository-relative path; a Rules check's rules file. */
  path?: string
  case?: string
  /** A case's 1-based line and column in its file. */
  line?: number
  column?: number
  description?: string
  /** A test file's listing problems, as one text. */
  error?: string
  children: TestNode[]
}

/** A case's item ID, unique under its projection (two test files may name cases alike). */
export const caseId = (path: string, id: string) => `case:${path}#${id}`

/** A check's node: its step, under its projection; a Rules check points at the rules file. */
function checkNode(id: string, projection: string, rules: string | undefined): TestNode {
  return {
    id: `check:${id}`,
    label: checkNames[id] ?? id,
    kind: 'check',
    projection,
    check: id,
    ...(id === 'rules' && rules ? {path: rules, line: 1, column: 1} : {}),
    children: [],
  }
}

/**
 * The tree: each projection with its checks (the defaults, its Rules when it has a rules file, then any other step its
 * last run reported, in order), the cases of the test files beside its comparator, and its rule tests' cases with
 * their coverage check; then each comparator test file no projection uses, with its cases.
 */
export function testTree(input: {
  projections: readonly {id: string; title: string}[]
  files: readonly ListedFile[]
  /** Each projection's last run's step IDs, in order. */
  reported?: ReadonlyMap<string, readonly string[]>
  /** Each projection's rules file, by projection. */
  rules?: ReadonlyMap<string, string>
}): TestNode[] {
  const cases = (file: ListedFile, projection?: string): TestNode[] =>
    file.cases.map(listed => ({
      id: caseId(file.path, listed.id),
      label: listed.name,
      kind: 'case',
      ...(projection ? {projection} : {}),
      path: file.path,
      case: listed.id,
      ...(listed.location ? {line: listed.location.line, column: listed.location.column} : {}),
      children: [],
    }))
  // Every rule tests file has its coverage check, even one without cases (one that doesn't parse, or an empty suite), so
  // a run shows why.
  const coverage = (file: ListedFile, projection: string): TestNode[] =>
    file.kind === 'rules'
      ? [{id: `coverage:${file.path}`, label: coverageLabel, kind: 'coverage', projection, path: file.path, children: []}]
      : []
  const projections = input.projections.map((projection): TestNode => {
    const own = input.files.filter(file => file.projections.includes(projection.id))
    const tested = (kind: ListedFile['kind']) => own.some(file => file.kind === kind && file.cases.length > 0)
    // Its cases stand for the comparator tests' step, and a rule tests file's coverage check for the rule tests'.
    const standIns: Record<string, boolean> = {
      'comparator-tests': tested('comparator'),
      'rule-tests': own.some(file => file.kind === 'rules'),
    }
    const rules = input.rules?.get(projection.id)
    const ids: string[] = [...defaultChecks, ...(rules ? ['rules'] : [])]
    for (const step of input.reported?.get(projection.id) ?? []) {
      const id = checkItem(step)
      if (standIns[id] === true) continue
      // A rules file since removed takes its steps with it, whatever the last run reported.
      if (rulesSteps.has(id) && input.rules !== undefined && rules === undefined) continue
      if (!ids.includes(id)) ids.push(id)
    }
    return {
      id: `projection:${projection.id}`,
      label: projection.title,
      kind: 'projection',
      projection: projection.id,
      description: projection.id,
      children: [
        ...ids.map(id => checkNode(id, projection.id, rules)),
        ...own.flatMap(file => [...cases(file, projection.id), ...coverage(file, projection.id)]),
      ],
    }
  })
  // A rule tests file always belongs to its projection.
  const unused = input.files
    .filter(file => file.kind === 'comparator')
    .filter(file => !file.projections.some(id => input.projections.some(projection => projection.id === id)))
    .map((file): TestNode => ({
      id: `file:${file.path}`,
      label: file.path,
      kind: 'file',
      path: file.path,
      description: 'used by no projection',
      children: cases(file),
    }))
  return [...projections, ...unused]
}

/** A check item's outcome: passed (with a warning, if any), failed, or skipped, with the steps' messages. */
export interface CheckOutcome {
  state: 'passed' | 'failed' | 'skipped'
  messages: string[]
  warning: boolean
}

/** How much each check status weighs when an item's steps combine: the worst decides. */
const statusRank = checkStatusRank satisfies Record<CheckStepSummary['status'], number>

/** The state an item takes from its steps' worst status: a warning passes, with its message. */
const checkStates: Record<CheckStepSummary['status'], CheckOutcome['state']> = {
  fail: 'failed',
  warn: 'passed',
  pass: 'passed',
  skip: 'skipped',
}

/** A step's status as the check reports it; one this version doesn't know counts as skipped. */
export function checkStatus(status: unknown): CheckStepSummary['status'] {
  return typeof status === 'string' && Object.hasOwn(statusRank, status) ? (status as CheckStepSummary['status']) : 'skip'
}

/**
 * A check run's steps as each item's outcome: an item fails if any of its steps failed, else passes if any passed or
 * warned (a warning passes, with its message), else is skipped. Items the run didn't report are skipped. Comparator
 * tests' step is left to its cases when the projection has some.
 */
export function checkOutcomes(steps: readonly CheckStepSummary[], items: readonly string[]): Map<string, CheckOutcome> {
  const found = new Map<string, {status: CheckStepSummary['status']; messages: string[]}>()
  for (const step of steps) {
    const id = checkItem(step.id)
    const status = checkStatus(step.status)
    const entry = found.get(id) ?? {status, messages: []}
    if (statusRank[status] > statusRank[entry.status]) entry.status = status
    if (step.message) {
      entry.messages.push(steps.filter(item => checkItem(item.id) === id).length > 1 ? `${step.title}: ${step.message}` : step.message)
    }
    found.set(id, entry)
  }
  const outcomes = new Map<string, CheckOutcome>()
  for (const id of items) {
    const entry = found.get(id)
    outcomes.set(id, {
      state: entry ? checkStates[entry.status] : 'skipped',
      messages: entry?.messages ?? ['Not checked'],
      warning: entry?.status === 'warn',
    })
  }
  return outcomes
}
