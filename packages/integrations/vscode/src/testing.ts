import * as vscode from 'vscode'
import type {RulesProblem} from '@githubnext/projections-schemas'
import type {Lease} from './backends.js'
import {listPath, ruleTestsListPath} from './comparator-tests/wire.js'
import {parseListing, parseRulesFiles, refusalMessage} from './comparator-tests/parse.js'
import {testsApi} from './testing/api.js'
import {runCases} from './testing/run-cases.js'
import {runChecks} from './testing/run-checks.js'
import {plan} from './testing/run.js'
import {TestState, type Watched} from './testing/state.js'
import {applyTree} from './testing/tree.js'
import {noop} from './noop.ts'
import {comparatorTestsWatchGlob, rulesWatchGlobs} from './definition-layout.js'
import {statusNotFound, statusOk, testRefreshMs} from './constants.ts'

/** Where a Rules check's findings go: the projection's problems in the folder, or none to clear them. */
export type ProblemsSink = (folder: vscode.WorkspaceFolder, projection: string, problems: readonly RulesProblem[] | undefined) => void

/** The projections a folder defines, by ID with their titles, and their changes (the side bar's models). */
export interface ProjectionSource {
  projections: (folder: vscode.WorkspaceFolder) => Promise<{id: string; title: string}[]>
  readonly onDidChange: vscode.Event<void>
}

/** A settled request's response, or its failure thrown as an error. */
function settledValue<T>(settled: PromiseSettledResult<T>): T {
  if (settled.status === 'fulfilled') return settled.value
  throw settled.reason instanceof Error ? settled.reason : new Error(String(settled.reason))
}

/**
 * Projections in VS Code's Testing view: one item per projection, whose children are its checks (`projections
 * check`'s steps, through the `check` tool, its Rules among them), its comparator tests and its rule tests, one per
 * case at its line in the `comparator.test.yaml` or `rules.test.yaml` (so the gutter runs them); a comparator test file
 * no projection uses is an item of its own. Listing and running go through the folder's shared `projections serve
 * --stdio` backend (`GET /api/comparator-tests` and `GET /api/rule-tests`, `POST /api/comparator-tests/run` and `POST
 * /api/rule-tests/run`); the view lists again when the backend reports working tree changes. Running tests needs no
 * trust (comparators and rules run sandboxed; checks run what the workspace's trust allows); the **Update snapshots**
 * profile, which writes comparator tests' snapshot files, exists only in a trusted workspace (the backend's
 * `--trust`). Results are in Test Results; a Rules check's findings are in Problems (`onProblems`), as definition
 * problems are.
 */
export class ProjectionTests implements vscode.Disposable {
  readonly controller: vscode.TestController
  private readonly state: TestState
  private readonly runProfile: vscode.TestRunProfile
  private updateProfile: vscode.TestRunProfile | undefined
  private readonly disposables: vscode.Disposable[] = []
  private applying: ReturnType<typeof setTimeout> | undefined
  private readonly watched: Map<string, Watched>

  private readonly lease: (folder: vscode.WorkspaceFolder) => Lease
  private readonly source: ProjectionSource
  private readonly output: vscode.LogOutputChannel
  private readonly onProblems: ProblemsSink

  constructor(
    lease: (folder: vscode.WorkspaceFolder) => Lease,
    source: ProjectionSource,
    output: vscode.LogOutputChannel,
    onProblems: ProblemsSink,
  ) {
    this.lease = lease
    this.source = source
    this.output = output
    this.onProblems = onProblems
    this.controller = vscode.tests.createTestController('projections', 'Projections')
    this.state = new TestState(this.controller)
    this.watched = this.state.watched
    this.controller.refreshHandler = () => this.scan(true)
    this.runProfile = this.controller.createRunProfile(
      'Run',
      vscode.TestRunProfileKind.Run,
      (request, token) => this.run(request, token, false),
      true,
    )
    if (vscode.workspace.isTrusted) this.addUpdateProfile()
    const watchers = [comparatorTestsWatchGlob, ...rulesWatchGlobs].map(glob => vscode.workspace.createFileSystemWatcher(glob))
    this.disposables.push(
      this.controller,
      ...watchers,
      ...watchers.flatMap(watcher => [
        watcher.onDidCreate(uri => this.touched(uri)),
        watcher.onDidChange(uri => this.touched(uri)),
        watcher.onDidDelete(uri => this.touched(uri)),
      ]),
      vscode.workspace.onDidChangeWorkspaceFolders(() => void this.scan(true)),
      vscode.workspace.onDidGrantWorkspaceTrust(() => this.addUpdateProfile()),
      source.onDidChange(() => {
        clearTimeout(this.applying)
        this.applying = setTimeout(() => {
          for (const watched of this.watched.values()) void this.apply(watched)
        }, testRefreshMs)
      }),
    )
    void this.scan(false)
  }

  /** Writes snapshots: only in a trusted workspace, as the backend's `--trust` allows. */
  private addUpdateProfile() {
    this.updateProfile ??= this.controller.createRunProfile(
      'Update snapshots',
      vscode.TestRunProfileKind.Run,
      (request, token) => this.run(request, token, true),
      false,
    )
  }

  /** Watches every folder (the side bar holds its backend already) and lists its test files. */
  async scan(refresh: boolean): Promise<void> {
    const folders = vscode.workspace.workspaceFolders ?? []
    for (const key of Array.from(this.watched.keys())) if (!folders.some(folder => folder.uri.toString() === key)) this.unwatch(key)
    await Promise.all(
      folders.map(folder => {
        const fresh = !this.watched.has(folder.uri.toString())
        this.watch(folder)
        return fresh || refresh ? this.refresh(folder) : Promise.resolve()
      }),
    )
  }

  private touched(uri: vscode.Uri) {
    const folder = vscode.workspace.getWorkspaceFolder(uri)
    if (folder) this.schedule(folder)
  }

  private watch(folder: vscode.WorkspaceFolder) {
    const key = folder.uri.toString()
    if (this.watched.has(key)) return
    const watched: Watched = {folder, lease: this.lease(folder), files: [], rules: new Map(), reported: new Map()}
    this.watched.set(key, watched)
    const subscribe = (runner: {onNotification: (listener: (method: string) => void) => () => void}) => {
      watched.unsubscribe?.()
      watched.unsubscribe = runner.onNotification(method => {
        if (method === 'changes') this.schedule(folder)
      })
    }
    // A replaced backend (trust granted, or it exited) is subscribed to and listed again.
    watched.lease.onDidChange(runner => {
      subscribe(runner)
      this.schedule(folder)
    })
    void watched.lease.current().then(subscribe, noop)
  }

  private unwatch(key: string) {
    const watched = this.watched.get(key)
    if (!watched) return
    clearTimeout(watched.timer)
    watched.unsubscribe?.()
    watched.lease.dispose()
    this.watched.delete(key)
    for (const [id, item] of this.state.items()) {
      if (this.state.data.get(item)?.folder.uri.toString() === key) this.controller.items.delete(id)
    }
  }

  private schedule(folder: vscode.WorkspaceFolder) {
    const watched = this.watched.get(folder.uri.toString())
    if (!watched) return
    clearTimeout(watched.timer)
    watched.timer = setTimeout(() => void this.refresh(folder), testRefreshMs)
  }

  /** Lists a folder's comparator and rule test files again, then applies its tree. */
  async refresh(folder: vscode.WorkspaceFolder): Promise<void> {
    const watched = this.watched.get(folder.uri.toString())
    if (!watched) return
    const warn = (error: unknown) =>
      this.output.warn(`Projection tests in ${folder.name}: ${error instanceof Error ? error.message : String(error)}`)
    try {
      const runner = await watched.lease.current()
      const [comparators, rules] = await Promise.allSettled([
        runner.request({method: 'GET', path: listPath}),
        runner.request({method: 'GET', path: ruleTestsListPath}),
      ])
      // Each listing applies on its own: one that fails keeps its last files and never holds the other back.
      let comparatorFiles = watched.files.filter(file => file.kind === 'comparator')
      let ruleFiles = watched.files.filter(file => file.kind === 'rules')
      try {
        comparatorFiles = parseListing(this.checked(settledValue(comparators)))
      } catch (error) {
        warn(error)
      }
      try {
        const listed = settledValue(rules)
        // A CLI from before rule tests doesn't know the route: its comparator tests are still listed.
        const known = listed.status !== statusNotFound
        ruleFiles = known ? parseListing(this.checked(listed), 'rules') : []
        watched.rules = known ? parseRulesFiles(listed.body) : new Map<string, string>()
      } catch (error) {
        warn(error)
      }
      watched.files = [...comparatorFiles, ...ruleFiles]
    } catch (error) {
      warn(error)
    }
    await this.apply(watched)
  }

  /** A listing's body, or why the backend refused it. */
  private checked(response: {status: number; body: unknown}): unknown {
    if (response.status !== statusOk) throw new Error(refusalMessage(response.status, response.body))
    return response.body
  }

  /** The folder's tree (`testTree`) as test items, reusing the items it had so their results stay. */
  private async apply(watched: Watched) {
    const projections = await this.source.projections(watched.folder).catch(() => [])
    applyTree(this.state, watched, projections)
  }

  /** Runs the request's checks (one `check` per projection) and comparator cases (one run per file and projection). */
  private async run(request: vscode.TestRunRequest, token: vscode.CancellationToken, update: boolean): Promise<void> {
    const run = this.controller.createTestRun(request)
    const abort = new AbortController()
    const cancelled = token.onCancellationRequested(() => abort.abort())
    try {
      const {checks, cases} = plan(this.state, request, update)
      for (const entry of [...checks, ...cases]) {
        for (const item of entry.items) {
          run.started(item)
          this.state.record(item, 'started')
        }
      }
      for (const entry of checks) {
        if (abort.signal.aborted) break
        await runChecks(this.state, run, entry, abort.signal, watched => this.apply(watched), this.onProblems)
      }
      for (const entry of cases) {
        if (abort.signal.aborted) break
        await runCases(this.state, run, entry, update, abort.signal)
      }
      if (abort.signal.aborted) {
        for (const [key, outcome] of this.state.recorded) {
          if (outcome.state === 'started') this.state.recorded.set(key, {state: 'skipped', messages: []})
        }
      }
    } finally {
      cancelled.dispose()
      run.end()
    }
  }

  /** For tests: the items, the last outcomes, and running through a profile as the Testing view does. */
  api() {
    return testsApi(
      this.state,
      () => this.scan(true),
      () => ({run: this.runProfile, update: this.updateProfile}),
    )
  }

  dispose() {
    clearTimeout(this.applying)
    for (const key of Array.from(this.watched.keys())) this.unwatch(key)
    for (const disposable of this.disposables.splice(0)) disposable.dispose()
  }
}
