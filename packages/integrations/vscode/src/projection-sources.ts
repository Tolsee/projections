import * as vscode from 'vscode'
import {
  comparatorTestsPath,
  definitionFile as findDefinition,
  environmentPath,
  ruleTestsPaths,
  rulesPathCandidates,
  type LayoutReader,
} from './definition-layout.js'
import {definitionModel, flattenSources, type DefinitionNode, type ScenariosFile, type SourceItem} from './configuration-model.js'
import {sourceParts} from './definition.js'
import {parseScenarios, scenariosFor} from './develop-model.js'
import type {BundledDocs} from './docs.js'
import type {QuickPicks} from './pickers.js'
import type {Sidebar} from './sidebar.js'
import {filesFound} from './constants.ts'

/** How the workspace's file system reads a folder's project, for `definition-layout.ts`. */
function workspaceReader(folder: vscode.WorkspaceFolder): LayoutReader {
  const at = (path: string) => vscode.Uri.joinPath(folder.uri, ...path.split('/'))
  return {
    // Read the directory itself: file search skips dot-directories and ignored files, which definitions live in.
    list: path =>
      vscode.workspace.fs.readDirectory(at(path)).then(
        entries => entries.map(([name, type]) => ({name, directory: (type & vscode.FileType.Directory) !== 0})),
        () => [],
      ),
    read: path => vscode.workspace.fs.readFile(at(path)).then(bytes => new TextDecoder().decode(bytes)),
  }
}

/** The definition file (`<id>/projection.json`, or a flat one, in `.github/projections` or `.projections`) that defines a projection. */
export async function definitionFile(folder: vscode.WorkspaceFolder, id: string): Promise<vscode.Uri | undefined> {
  const path = await findDefinition(workspaceReader(folder), id)
  return path === undefined ? undefined : vscode.Uri.joinPath(folder.uri, ...path.split('/'))
}

/** Whether a workspace file exists. */
const exists = (uri: vscode.Uri) =>
  vscode.workspace.fs.stat(uri).then(
    () => true,
    () => false,
  )

/** A definition's renderer's `scenarios.json` files (by its name, or the package holding its bundle), with their scenarios. */
async function rendererScenarios(folder: vscode.WorkspaceFolder, definition: Parameters<typeof sourceParts>[0]): Promise<ScenariosFile[]> {
  const renderer =
    typeof definition.renderer === 'string'
      ? {label: definition.renderer}
      : {
          label: definition.renderer.bundle,
          bundle: definition.renderer.bundle,
        }
  const found: ScenariosFile[] = []
  for (const uri of await vscode.workspace.findFiles(
    new vscode.RelativePattern(folder, '**/scenarios.json'),
    '**/{node_modules,.git,dist}/**',
    filesFound,
  )) {
    const text = await vscode.workspace.fs.readFile(uri).then(
      bytes => new TextDecoder().decode(bytes),
      () => '',
    )
    const parsed = parseScenarios(text)
    const path = vscode.workspace.asRelativePath(uri, false)
    const directory = path.split('/').slice(0, -1).join('/')
    if (
      parsed &&
      scenariosFor(
        {
          directory,
          ...(parsed.renderer ? {renderer: parsed.renderer} : {}),
        },
        renderer,
      )
    ) {
      found.push({path, directory, count: parsed.scenarios.length})
    }
  }
  return found
}

/** Go to Source…'s buttons: open in this group, and open documentation in VS Code or on GitHub. */
interface SourceButtons {
  here: vscode.QuickInputButton
  read: vscode.QuickInputButton
  github: vscode.QuickInputButton
}

/** An entry's buttons: a file opens in this group; Configure… reads its docs; a built-in's docs open here or on GitHub. */
function sourceButtons(item: SourceItem, {here, read, github}: SourceButtons): vscode.QuickInputButton[] {
  if (item.file) return [here]
  if (item.command) return item.docs ? [read, github] : []
  return item.docs ? [here, github] : []
}

/** An entry's codicon: a file's, Configure…'s gear, or a built-in's book. */
function sourceIcon(item: SourceItem): string {
  if (item.file) return 'file'
  return item.command ? 'settings-gear' : 'book'
}

/** What is behind a projection: the Definition view's model of it, and Go to Source…, which opens its files. */
export class ProjectionSources {
  /** For tests: the items Go to Source… showed last. */
  last: string[] = []

  private readonly sidebar: Sidebar
  private readonly docs: BundledDocs
  private readonly picks: QuickPicks

  constructor(sidebar: Sidebar, docs: BundledDocs, picks: QuickPicks) {
    this.sidebar = sidebar
    this.docs = docs
    this.picks = picks
  }

  /**
   * What is behind a projection, as one model (`definitionModel`): the Definition view shows it and Go to Source…
   * flattens it (`sourceItems`). Its definition file, parts, the comparator's tests, a custom renderer's source entry,
   * the renderer's scenarios, its structural rules and their tests, and the environment, those that exist.
   */
  async nodes(folder: vscode.WorkspaceFolder, id: string): Promise<DefinitionNode[]> {
    const model = this.sidebar.model(folder)
    await model.load()
    const definition = model.definition(id)
    const file = await definitionFile(folder, id)
    const relative = (uri: vscode.Uri) => vscode.workspace.asRelativePath(uri, false)
    const at = (path: string) => vscode.Uri.joinPath(folder.uri, ...path.replace(/^\.\//u, '').split('/'))
    const parts = definition ? sourceParts(definition, await this.docs.index()) : []
    const comparator = parts.find(part => part.part === 'comparator')?.file
    const tests = comparator === undefined ? undefined : comparatorTestsPath(comparator)
    const bundle =
      definition && typeof definition.renderer !== 'string'
        ? definition.renderer.bundle.replace(/^\.\//u, '').replace(/\/+$/u, '')
        : undefined
    // A custom renderer's package: its bundle's directory, or the one above a built `dist`/`build`.
    const packageDir = bundle ? bundle.replace(/\/(?:dist|build|out)$/u, '') : undefined
    let rendererSource: string | undefined
    // An entry of its own, else the view module `rendererConfig({view})` generates the entry for.
    const candidates = [
      'src/index.tsx',
      'src/index.ts',
      'src/main.tsx',
      'src/main.ts',
      'src/index.js',
      'src/view.tsx',
      'src/view.ts',
      'index.html',
    ]
    for (const candidate of packageDir ? candidates : []) {
      if (await exists(at(`${packageDir}/${candidate}`))) {
        rendererSource = `${packageDir}/${candidate}`
        break
      }
    }
    const environmentFile = file ? environmentPath(relative(file)) : undefined
    const environment = environmentFile === undefined ? undefined : at(environmentFile)
    let rules: string | undefined
    for (const candidate of file ? rulesPathCandidates(relative(file)) : []) {
      if (await exists(at(candidate))) {
        rules = candidate
        break
      }
    }
    let ruleTests: string | undefined
    for (const candidate of rules === undefined ? [] : ruleTestsPaths(rules)) {
      if (await exists(at(candidate))) {
        ruleTests = candidate
        break
      }
    }
    return definitionModel({
      ...(file ? {definition: relative(file)} : {}),
      parts,
      ...(tests && tests !== comparator && (await exists(at(tests))) ? {comparatorTests: tests} : {}),
      ...(rendererSource ? {rendererSource} : {}),
      ...(rules ? {rules} : {}),
      ...(ruleTests ? {ruleTests} : {}),
      ...(definition ? {scenarios: await rendererScenarios(folder, definition)} : {}),
      ...(environment && (await exists(environment)) ? {environment: relative(environment)} : {}),
    })
  }

  /**
   * Opens one of Go to Source…'s entries, never outside VS Code: a file in an editor, a built-in's bundled docs in the
   * Markdown preview, Configure… the default comparator. To the side of the projection tab unless `here`.
   */
  async open(folder: vscode.WorkspaceFolder, item: SourceItem, here = false) {
    if (item.file) {
      await vscode.window.showTextDocument(vscode.Uri.joinPath(folder.uri, ...item.file.split('/')), {
        viewColumn: here ? vscode.ViewColumn.Active : vscode.ViewColumn.Beside,
        preview: true,
      })
      return
    }
    if (item.command) {
      await vscode.commands.executeCommand(item.command)
      return
    }
    if (item.docs) await this.docs.open(item.docs, {here})
  }

  /**
   * Go to Source…: the files behind the projection in front. One file opens directly; several are a quick pick grouped
   * by part (definition, extractor, comparator, renderer, environment), opening to the side unless its "Open in this
   * group" button is used. A built-in opens its bundled docs in VS Code; the default comparator, Configure… (its docs a
   * button). Only an item's Open Documentation on GitHub button leaves VS Code.
   */
  async goTo(folder: vscode.WorkspaceFolder, id: string) {
    const items = flattenSources(await this.nodes(folder, id))
    const open = (item: SourceItem, here = false) => this.open(folder, item, here)
    const files = items.filter(item => item.file)
    this.last = items.map(item => `${item.group}: ${item.label}`)
    // One real file (built-ins leave only the definition): it opens directly.
    if (files.length === 1) {
      await open(files[0]!)
      return
    }
    type Entry = vscode.QuickPickItem & {item?: SourceItem}
    const here: vscode.QuickInputButton = {iconPath: new vscode.ThemeIcon('go-to-file'), tooltip: 'Open in this group'}
    const read: vscode.QuickInputButton = {iconPath: new vscode.ThemeIcon('book'), tooltip: 'Open Documentation'}
    const github: vscode.QuickInputButton = {iconPath: new vscode.ThemeIcon('link-external'), tooltip: 'Open Documentation on GitHub'}
    const entries: Entry[] = []
    for (const item of items) {
      if (entries.at(-1)?.item?.group !== item.group) entries.push({label: item.group, kind: vscode.QuickPickItemKind.Separator})
      const buttons = sourceButtons(item, {here, read, github})
      entries.push({
        label: `$(${sourceIcon(item)}) ${item.label}`,
        ...(item.description ? {description: item.description} : {}),
        ...(buttons.length ? {buttons} : {}),
        item,
      })
    }
    const pick = vscode.window.createQuickPick<Entry>()
    pick.items = entries
    pick.title = `${this.sidebar.model(folder).title(id)}: Go to Source`
    pick.placeholder = 'The files behind this projection (they open to the side)'
    pick.matchOnDescription = true
    await new Promise<void>(resolve => {
      pick.onDidAccept(() => {
        const item = (pick.selectedItems[0] ?? pick.activeItems[0])?.item
        pick.hide()
        if (item) void open(item)
      })
      pick.onDidTriggerItemButton(event => {
        pick.hide()
        const item = event.item.item
        if (!item) return
        if (event.button === github) void this.docs.openOnGitHub(item.docs)
        else if (event.button === read && item.docs) void this.docs.open(item.docs)
        else void open(item, true)
      })
      pick.onDidHide(() => {
        this.picks.open--
        pick.dispose()
        resolve()
      })
      pick.show()
      this.picks.open++
    })
  }
}
