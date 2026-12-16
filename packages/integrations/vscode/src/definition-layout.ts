/*
 * Where a project keeps its projections. Each is a folder named after its ID in a definition directory
 * (`.github/projections` or `.projections`), holding its definition (`<id>/projection.json`), rules, comparator and
 * code. The flat layout (`<directory>/<id>.json` beside the others) is deprecated but still read for one release: a
 * projection's folder is looked for first, then the flat files. Comparator files are `comparator.yaml` in a
 * projection's folder or any `<name>.comparator.yaml`, their tests beside them. Nothing here imports VS Code.
 */

/** The directories, relative to a project, that hold projections, in the order they are read. */
export const definitionDirectories = ['.github/projections', '.projections'] as const

/** A projection folder's definition file. */
const definitionFileName = 'projection.json'

/** The file in a definition directory that configures environments: never a projection. */
const environmentFileName = 'environment.json'

/** The definition file of projection `id` in the folder layout, relative to the project. */
export const folderDefinitionPath = (directory: string, id: string) => `${directory}/${id}/${definitionFileName}`

/** The environment file of the definition directory holding a definition file (either layout), relative to the project. */
export function environmentPath(definition: string): string | undefined {
  const directory = definitionDirectories.find(candidate => definition.startsWith(`${candidate}/`))
  return directory === undefined ? undefined : `${directory}/${environmentFileName}`
}

/** Whether a file directly in a definition directory is a flat (deprecated) definition. */
const isFlatDefinition = (name: string) => name.endsWith('.json') && name !== environmentFileName

/** One entry of a directory listing. */
export interface LayoutEntry {
  name: string
  directory: boolean
}

/** How a caller reads its project: paths are project-relative and `/`-separated. */
export interface LayoutReader {
  /** The directory's entries; none when it doesn't exist. */
  list: (path: string) => PromiseLike<LayoutEntry[]>
  /** The file's text; rejects when it can't be read. */
  read: (path: string) => PromiseLike<string>
}

/** The ID a definition file declares, or undefined when it isn't (yet) a definition. */
async function declaredId(reader: LayoutReader, path: string): Promise<string | undefined> {
  try {
    const value: unknown = JSON.parse(await reader.read(path))
    if (typeof value === 'object' && value !== null && 'id' in value && typeof value.id === 'string') return value.id
  } catch {
    // Missing, unreadable or not (yet) valid JSON: not a definition here (the CLI reports invalid ones).
  }
  return undefined
}

/** The flat definition files directly in a definition directory, by name. */
async function flatFiles(reader: LayoutReader, directory: string): Promise<string[]> {
  const entries = await reader.list(directory)
  return entries
    .filter(entry => !entry.directory && isFlatDefinition(entry.name))
    .map(entry => `${directory}/${entry.name}`)
    .toSorted()
}

/**
 * Each definition file in a project, by the ID it declares: every projection folder's `projection.json` first, then
 * the flat files; the first file for an ID wins (defining one in both layouts is the CLI's error to report).
 */
export async function definitionFiles(reader: LayoutReader): Promise<Map<string, string>> {
  const found = new Map<string, string>()
  const add = async (path: string) => {
    const id = await declaredId(reader, path)
    if (id !== undefined && !found.has(id)) found.set(id, path)
  }
  for (const directory of definitionDirectories) {
    const folders = (await reader.list(directory)).filter(entry => entry.directory).map(entry => entry.name)
    for (const folder of folders.toSorted()) await add(folderDefinitionPath(directory, folder))
  }
  for (const directory of definitionDirectories) for (const path of await flatFiles(reader, directory)) await add(path)
  return found
}

/** The definition file that defines projection `id`: its folder's `projection.json`, else a flat file declaring it. */
export async function definitionFile(reader: LayoutReader, id: string): Promise<string | undefined> {
  for (const directory of definitionDirectories) {
    const path = folderDefinitionPath(directory, id)
    if ((await declaredId(reader, path)) === id) return path
  }
  for (const directory of definitionDirectories) {
    for (const path of await flatFiles(reader, directory)) if ((await declaredId(reader, path)) === id) return path
  }
  return undefined
}

/** A comparator file's name: `comparator.yaml` (or `.yml`), or one ending in `.comparator.yaml`. */
const comparatorFile = /(^|[/\\.])comparator\.(ya?ml)$/u
/** A named comparator file or its tests, anywhere: `X.comparator.yaml`, `X.comparator.test.yaml`. */
const namedComparator = /\.comparator(\.test)?\.ya?ml$/u
/** A bare `comparator.yaml` or its tests in a projection's folder (`.github/projections/<id>/comparator.test.yaml`). */
const folderComparator = /(?:^|\/)(?:\.github\/projections|\.projections)\/[^/]+\/comparator(\.test)?\.ya?ml$/u

/** The tests file beside a comparator file (`comparator.test.yaml`, `X.comparator.test.yaml`), or undefined for another path. */
export function comparatorTestsPath(comparator: string): string | undefined {
  return comparatorFile.test(comparator) ? comparator.replace(comparatorFile, '$1comparator.test.$2') : undefined
}

/**
 * Whether a `/`-separated path is a comparator file (`rules`) or a comparator's tests (`tests`), as the editor takes
 * them: any `X.comparator.yaml`, and a bare `comparator.yaml` only in a projection's folder, as `comparatorGlobs` match.
 */
export function comparatorKind(path: string): 'rules' | 'tests' | undefined {
  const match = namedComparator.exec(path) ?? folderComparator.exec(path)
  if (!match) return undefined
  return match[1] ? 'tests' : 'rules'
}

/** The suffixes of comparator files and their tests. */
const comparatorNames = ['comparator.yaml', 'comparator.yml', 'comparator.test.yaml', 'comparator.test.yml']

/**
 * Globs for comparator files and their tests: any `*.comparator.yaml`, and a bare `comparator.yaml` only in a
 * projection's folder (so unrelated files of that name aren't taken for one).
 */
export const comparatorGlobs = [
  ...comparatorNames.map(name => `**/*.${name}`),
  ...definitionDirectories.flatMap(directory => comparatorNames.map(name => `**/${directory}/*/${name}`)),
]

/** One glob a file watcher can take for every comparator tests file (and the odd `xcomparator.test.yaml`, harmlessly). */
export const comparatorTestsWatchGlob = '**/*comparator.test.{yaml,yml}'

/** Globs file watchers take for every rules file and rule tests file (`rules.yaml`, `X.rules.test.yaml`). */
export const rulesWatchGlobs = ['**/*rules.{yaml,yml}', '**/*rules.test.{yaml,yml}']

/**
 * Where a definition's structural rules may be: `rules.yaml` (or `.yml`) beside a folder's `projection.json`, or, in
 * the deprecated flat layout, `<id>.rules.yaml` beside `<id>.json`.
 */
export function rulesPathCandidates(definition: string): string[] {
  const folder = /^(.*\/)projection\.json$/u.exec(definition)
  const stem = folder ? `${folder[1]}rules` : definition.replace(/\.json$/u, '.rules')
  return [`${stem}.yaml`, `${stem}.yml`]
}

/**
 * Where a rules file's tests may be, as the CLI discovers them: beside it, `rules.test.yaml` or `rules.test.yml` for
 * `rules.yaml` (either extension, whatever the rules file's), `X.rules.test.yaml` for `X.rules.yaml`.
 */
export function ruleTestsPaths(rules: string): string[] {
  const stem = rules.replace(/rules\.ya?ml$/u, 'rules.test')
  return [`${stem}.yaml`, `${stem}.yml`]
}
