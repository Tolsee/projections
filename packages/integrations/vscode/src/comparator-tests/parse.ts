import {
  diagnostics,
  given,
  location,
  record,
  repositoryPath,
  strings,
  text,
  type CaseFailure,
  type CaseResult,
  type FileResult,
  type ListedFile,
} from './wire.ts'
import {refusedRunQuoted} from '../constants.ts'

/** What each kind of test file holds, in words. */
const testsNames: Record<ListedFile['kind'], string> = {comparator: 'comparator tests', rules: 'rule tests'}

/** `GET /api/comparator-tests`' (or, as `rules`, `GET /api/rule-tests`') body: its files, dropping malformed entries. */
export function parseListing(body: unknown, kind: ListedFile['kind'] = 'comparator'): ListedFile[] {
  const files = record(body)?.files
  if (!Array.isArray(files)) throw new TypeError(`The backend listed ${testsNames[kind]} in an unexpected shape`)
  return files.flatMap(entry => {
    const file = record(entry)
    if (!file || !repositoryPath(file.path)) return []
    const cases = (Array.isArray(file.cases) ? file.cases : []).flatMap(value => {
      const item = record(value)
      const id = text(item?.id)
      if (!item || !id) return []
      const where = location(item.location)
      return [{id, name: text(item.name) ?? id, ...(where ? {location: where} : {})}]
    })
    return [
      {
        path: file.path,
        kind,
        comparator: text(kind === 'rules' ? file.rules : file.comparator) ?? '',
        projections: strings(file.projections),
        cases,
        diagnostics: diagnostics(file.diagnostics),
      },
    ]
  })
}

function failures(value: unknown): CaseFailure[] {
  if (!Array.isArray(value)) return []
  return value.flatMap(entry => {
    const item = record(entry)
    const message = text(item?.message)
    if (!item || !message) return []
    const where = location(item.location)
    return [
      {
        message,
        ...given('expectation', text(item.expectation)),
        ...(where ? {location: where} : {}),
        ...('expected' in item ? {expected: item.expected} : {}),
        ...('actual' in item ? {actual: item.actual} : {}),
        ...given('diff', text(item.diff)),
      },
    ]
  })
}

/** `GET /api/rule-tests`' every projection's rules file, tested or not, by projection. */
export function parseRulesFiles(body: unknown): Map<string, string> {
  const listed = record(body)?.rules
  const found = new Map<string, string>()
  for (const entry of Array.isArray(listed) ? listed : []) {
    const item = record(entry)
    const projection = text(item?.projection)
    if (item && projection && repositoryPath(item.path)) found.set(projection, item.path)
  }
  return found
}

/** A rule tests run's rule coverage problems (`{rule, problems, location}`), one diagnostic per problem. */
function coverage(value: unknown) {
  if (!Array.isArray(value)) return []
  return value.flatMap(entry => {
    const item = record(entry)
    const rule = text(item?.rule)
    if (!item || !rule) return []
    const where = location(item.location)
    return strings(item.problems).map(problem => ({message: `${rule}: ${problem}`, ...(where ? {location: where} : {})}))
  })
}

/** `POST /api/comparator-tests/run`'s (or `POST /api/rule-tests/run`'s) body: one result per file and projection. */
export function parseResults(body: unknown): FileResult[] {
  const results = record(body)?.results
  if (!Array.isArray(results)) throw new TypeError('The backend reported comparator test results in an unexpected shape')
  return results.flatMap(entry => {
    const result = record(entry)
    if (!result || !repositoryPath(result.path)) return []
    const cases = (Array.isArray(result.cases) ? result.cases : []).flatMap(value => {
      const item = record(value)
      const id = text(item?.id)
      const status = item?.status
      if (!item || !id || (status !== 'pass' && status !== 'fail' && status !== 'skip')) return []
      const where = location(item.location)
      return [
        {
          id,
          name: text(item.name) ?? id,
          status,
          ...(where ? {location: where} : {}),
          ...(typeof item.durationMs === 'number' && Number.isFinite(item.durationMs) ? {durationMs: item.durationMs} : {}),
          ...given('message', text(item.message)),
          failures: failures(item.failures),
        } satisfies CaseResult,
      ]
    })
    return [
      {
        path: result.path,
        ...given('comparator', text(result.comparator)),
        projection: text(result.projection) ?? null,
        cases,
        written: strings(result.written),
        diagnostics: diagnostics(result.diagnostics),
        coverage: coverage(result.coverage),
      },
    ]
  })
}

/** Why a run request was refused: the diagnostics' messages, else the status. */
export function refusalMessage(status: number, body: unknown): string {
  const found = diagnostics(record(body)?.diagnostics).map(item => item.message)
  if (found.length) return found.join('\n')
  return typeof body === 'string' && body ? `${body.slice(0, refusedRunQuoted)} (${status})` : `The backend refused the run (${status})`
}
