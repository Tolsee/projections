import * as vscode from 'vscode'
import type {RulesProblem} from '@githubnext/projections-schemas'
import type {Runner} from './runner.js'
import {finishedJob} from './folder-model/requests.js'
import {diagnosticsByFile, enforcementSentence, parseEnforcement, type ProblemSeverity} from './rules-problems-model.js'
import {problemLineEnd} from './constants.ts'

/** Where `POST /api/enforce` is: a backend job that extracts the working tree and enforces each projection's rules on it. */
export const enforcePath = '/api/enforce'

const severities: Record<ProblemSeverity, vscode.DiagnosticSeverity> = {
  error: vscode.DiagnosticSeverity.Error,
  warning: vscode.DiagnosticSeverity.Warning,
  information: vscode.DiagnosticSeverity.Information,
}

/** A problem in Problems, for tests: its file, 1-based line, severity, message and rule. */
export interface ShownProblem {
  path: string
  line: number
  severity: ProblemSeverity
  message: string
  code: string
}

/**
 * Projections' structural rules in Problems (source `projections enforce`): each projection's findings from its last
 * Rules check or Enforce Structural Rules, at the code a violation's evidence cites, else at its rule in the rules
 * file. A required rule's violation is an error and an advisory rule's a warning; excepted violations are accepted, so
 * they aren't problems. A projection's next run replaces its findings.
 */
export class RulesProblems implements vscode.Disposable {
  private readonly collection = vscode.languages.createDiagnosticCollection('projections-enforce')
  /** Each projection's problems, by `<folder>|<projection>`. */
  private readonly found = new Map<string, {folder: vscode.WorkspaceFolder; problems: readonly RulesProblem[]}>()
  private shown: ShownProblem[] = []
  /** A removed folder's findings go with it: it can't be run again to replace them. */
  private readonly folders = vscode.workspace.onDidChangeWorkspaceFolders(event => {
    for (const folder of event.removed) this.clear(folder)
  })

  /** Replaces a projection's problems (none, or `undefined`, clears them). A folder no longer open takes none. */
  set(folder: vscode.WorkspaceFolder, projection: string, problems: readonly RulesProblem[] | undefined): void {
    // A run that finishes after its folder was removed is ignored.
    if (!vscode.workspace.workspaceFolders?.some(open => open.uri.toString() === folder.uri.toString())) return
    const key = `${folder.uri.toString()}|${projection}`
    if (problems !== undefined && problems.length > 0) this.found.set(key, {folder, problems})
    else this.found.delete(key)
    this.publish()
  }

  /** Clears every projection's problems in a folder. */
  clear(folder: vscode.WorkspaceFolder): void {
    for (const key of this.found.keys()) if (key.startsWith(`${folder.uri.toString()}|`)) this.found.delete(key)
    this.publish()
  }

  private publish() {
    const files = new Map<string, {uri: vscode.Uri; diagnostics: vscode.Diagnostic[]}>()
    const shown: ShownProblem[] = []
    for (const {folder, problems} of this.found.values()) {
      for (const [path, items] of diagnosticsByFile(problems)) {
        const uri = vscode.Uri.joinPath(folder.uri, ...path.split('/'))
        const entry = files.get(uri.toString()) ?? {uri, diagnostics: []}
        files.set(uri.toString(), entry)
        for (const item of items) {
          // VS Code clamps the range to the line, so a finding underlines its line from its column.
          const diagnostic = new vscode.Diagnostic(
            new vscode.Range(item.line, item.column, item.line, problemLineEnd),
            item.message,
            severities[item.severity],
          )
          diagnostic.source = 'projections enforce'
          diagnostic.code = item.code
          entry.diagnostics.push(diagnostic)
          shown.push({path, line: item.line + 1, severity: item.severity, message: item.message, code: item.code})
        }
      }
    }
    this.collection.clear()
    for (const {uri, diagnostics} of files.values()) this.collection.set(uri, diagnostics)
    this.shown = shown
  }

  /** For tests: every problem shown. */
  problems(): ShownProblem[] {
    return this.shown
  }

  dispose(): void {
    this.folders.dispose()
    this.collection.dispose()
  }
}

/** What Enforce Structural Rules found: each projection's sentence, and whether any failed or couldn't be enforced. */
export interface Enforced {
  sentences: string[]
  failed: boolean
  warned: boolean
}

/**
 * Enforces a folder's structural rules (every projection with a rules file, or one) on its working tree through the
 * backend, puts what they find in Problems, and says how they stand; nothing when it was cancelled.
 */
export async function enforceRules(
  runner: Runner,
  folder: vscode.WorkspaceFolder,
  problems: RulesProblems,
  projection: string | undefined,
  signal: AbortSignal,
): Promise<Enforced | undefined> {
  // A job, which takes as long as the extractions do; cancelling it answers nothing.
  const job = await finishedJob(runner, enforcePath, projection ? {projection} : {}, signal)
  if (!job || job.status === 'cancelled') return undefined
  if (job.status === 'failed') throw new Error(job.diagnostics.map(item => item.message).join('; ') || 'Enforcing the rules failed')
  const results = parseEnforcement(job.enforcement)
  if (!projection) problems.clear(folder)
  for (const result of results) problems.set(folder, result.projection, result.problems)
  return {
    sentences: results.map(enforcementSentence),
    failed: results.some(result => result.enforcement === 'fail'),
    warned: results.some(result => result.enforcement === 'warn'),
  }
}
