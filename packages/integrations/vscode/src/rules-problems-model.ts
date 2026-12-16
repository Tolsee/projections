/*
 * A projection's structural rules findings as Problems, without VS Code: the problems a Rules check step or `POST
 * /api/enforce` reports (the SARIF log's results: each unexcepted violation at the code its evidence cites, else at
 * its rule in the rules file; a rule that errs or is inconclusive at the rule; a stale or loose exception at the
 * exception; rules that couldn't be enforced at their place), each a diagnostic. A required rule's violation is an
 * error and an advisory rule's a warning, so they stay apart; an excepted violation is accepted, so it is none.
 * Nothing here imports VS Code, so it is unit tested on its own; `rules-problems.ts` publishes it.
 */
import type {RulesProblem} from '@githubnext/projections-schemas'
import {record, repositoryPath, text} from './comparator-tests/wire.ts'

/** A diagnostic's severity, VS Code's names. */
export type ProblemSeverity = 'error' | 'warning' | 'information'

/** Each SARIF level's severity: a failure an error, an advisory rule's violation a warning, an inconclusive rule information. */
export const problemSeverities = {
  error: 'error',
  warning: 'warning',
  note: 'information',
} as const satisfies Record<RulesProblem['level'], ProblemSeverity>

/** The steps of `projections check` whose problems are the structural rules': enforcing them and their tests. */
export const rulesSteps = new Set(['rules', 'rule-tests'])

/** A problem as a diagnostic: its file, 0-based line and column, severity, message and code (its rule). */
export interface ProblemDiagnostic {
  path: string
  line: number
  column: number
  severity: ProblemSeverity
  message: string
  code: string
}

/** Whether a reported level is one of SARIF's. */
const isLevel = (level: unknown): level is RulesProblem['level'] => typeof level === 'string' && Object.hasOwn(problemSeverities, level)

/** A 1-based line or column, when the value is one. */
function position(key: 'line' | 'column', value: unknown): Partial<Record<'line' | 'column', number>> {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 1 ? {[key]: value} : {}
}

/** The well-formed problems of a reported list, dropping anything else. */
export function parseProblems(value: unknown): RulesProblem[] {
  if (!Array.isArray(value)) return []
  return value.flatMap(entry => {
    const item = record(entry)
    const rule = text(item?.rule)
    const level = item?.level
    const message = text(item?.message)
    const where = record(item?.location)
    if (!rule || !isLevel(level) || !message || !where || !repositoryPath(where.path)) return []
    return [{rule, level, message, location: {path: where.path, ...position('line', where.line), ...position('column', where.column)}}]
  })
}

/** The structural rules' problems a check run reported: its Rules and Rule tests steps'. */
export function stepProblems(steps: readonly {id: string; problems?: unknown}[]): RulesProblem[] {
  return steps.filter(step => rulesSteps.has(step.id)).flatMap(step => parseProblems(step.problems))
}

/** A problem as a diagnostic, at its line (the file's first when it has none) and column. */
export function problemDiagnostic(problem: RulesProblem): ProblemDiagnostic {
  return {
    path: problem.location.path,
    line: (problem.location.line ?? 1) - 1,
    column: (problem.location.column ?? 1) - 1,
    severity: problemSeverities[problem.level],
    message: problem.message,
    code: problem.rule,
  }
}

/** Every problem as a diagnostic, by file, each file's in order. */
export function diagnosticsByFile(problems: readonly RulesProblem[]): Map<string, ProblemDiagnostic[]> {
  const files = new Map<string, ProblemDiagnostic[]>()
  for (const problem of problems) {
    const diagnostic = problemDiagnostic(problem)
    const bucket = files.get(diagnostic.path)
    if (bucket) bucket.push(diagnostic)
    else files.set(diagnostic.path, [diagnostic])
  }
  return files
}

/** How a projection's rules stand in CI's terms. */
type Enforcement = 'pass' | 'warn' | 'fail'

/** One projection's enforcement, as `POST /api/enforce` reports it (its verification is the panel's, not read here). */
export interface ProjectionEnforcement {
  projection: string
  rules: string
  enforcement: Enforcement
  problems: RulesProblem[]
  /** Why its rules couldn't be enforced. */
  error?: string
}

const enforcements: readonly unknown[] = ['pass', 'warn', 'fail'] satisfies Enforcement[]
const isEnforcement = (value: unknown): value is Enforcement => enforcements.includes(value)

/** An enforcement job's `enforcement` (`POST /api/enforce`): each projection's enforcement, dropping malformed entries. */
export function parseEnforcement(body: unknown): ProjectionEnforcement[] {
  const projections = record(body)?.projections
  if (!Array.isArray(projections)) throw new TypeError('The backend enforced the rules in an unexpected shape')
  return projections.flatMap(entry => {
    const item = record(entry)
    const projection = text(item?.projection)
    if (!item || !projection) return []
    const error = text(record(item.error)?.message)
    return [
      {
        projection,
        rules: text(item.rules) ?? '',
        // Anything this version doesn't know fails, as a projection whose rules couldn't be enforced does.
        enforcement: isEnforcement(item.enforcement) ? item.enforcement : 'fail',
        problems: parseProblems(item.problems),
        ...(error ? {error} : {}),
      },
    ]
  })
}

/** How a projection's rules stand, in words: what failed or warned, by severity, or that they pass. */
export function enforcementSentence(result: ProjectionEnforcement): string {
  if (result.error) return `${result.projection}: the structural rules couldn't be enforced: ${result.error}`
  const count = (severity: ProblemSeverity) => result.problems.filter(problem => problemSeverities[problem.level] === severity).length
  const parts = [
    [count('error'), 'error', 'errors'],
    [count('warning'), 'advisory warning', 'advisory warnings'],
    [count('information'), 'note', 'notes'],
  ] as const
  const said = parts.filter(([n]) => n > 0).map(([n, one, many]) => `${n.toLocaleString()} ${n === 1 ? one : many}`)
  return said.length ? `${result.projection}: ${said.join(', ')}` : `${result.projection}: the structural rules pass`
}
