// The sections the api renderer lists declarations in, each led by the subject it holds.
import type {Entity, Extraction} from '@githubnext/projections-schemas'
import type {EntityChange} from '@githubnext/projections-renderer-sdk/presentation'
import type {SubjectIconName} from '@githubnext/projections-renderer-sdk/protocol'

/**
 * The sections a list of declarations is drawn in, in order, each a titled group led by the subject it holds: the
 * routes an HTTP API serves (`openapi-spec`'s operations and webhooks, `rails-routes`' routes, mounts, scopes and the
 * declarations it couldn't expand, `phoenix-routes`' routes, forwards, pipelines and live sessions, `laravel-routes`' routes and middleware), then every other declaration (an OpenAPI document's schemas, parameters and
 * responses are its components), then the security schemes those routes use.
 */
export type SectionId = 'routes' | 'declarations' | 'security'

export interface ApiSection {
  id: SectionId
  title: string
  icon: SubjectIconName
}

const routeKinds: ReadonlySet<string> = new Set([
  'operation',
  'webhook',
  'route',
  'mount',
  'scope',
  'forward',
  'pipeline',
  'live_session',
  'middleware',
  'unresolved',
])
const securityKinds: ReadonlySet<string> = new Set(['security-scheme'])
/** What an OpenAPI document declares besides its operations and security schemes: its components. */
const componentKinds: ReadonlySet<string> = new Set(['schema', 'property', 'value', 'parameter', 'response'])
export const sectionOrder: readonly SectionId[] = ['routes', 'declarations', 'security']

/**
 * Each of one revision's declarations' sections, by entity ID: the kind of the outermost declaration containing it
 * (`contains`), so a schema's properties stay with their schema and a scope's routes with their scope.
 */
export function declarationSections(extraction: Pick<Extraction, 'entities' | 'relationships'>): Map<string, SectionId> {
  const kinds = new Map(extraction.entities.map(entity => [entity.id, entity.kind]))
  const parents = new Map<string, string>()
  for (const relationship of extraction.relationships) {
    if (relationship.kind === 'contains' && !parents.has(relationship.to)) parents.set(relationship.to, relationship.from)
  }
  const sections = new Map<string, SectionId>()
  for (const id of kinds.keys()) {
    let root = id
    const seen = new Set([id])
    for (let up = parents.get(root); up !== undefined && kinds.has(up) && !seen.has(up); up = parents.get(root)) {
      seen.add(up)
      root = up
    }
    const kind = kinds.get(root) ?? ''
    sections.set(id, sectionOfKind(kind))
  }
  return sections
}

/** The section a root declaration's kind puts it in: routes, security, or else declarations. */
function sectionOfKind(kind: string): SectionId {
  if (routeKinds.has(kind)) return 'routes'
  return securityKinds.has(kind) ? 'security' : 'declarations'
}

/**
 * A row's section: its shown revision's entity's in that revision (`side`, or in the diff After's, Before's for a
 * removed one), so a declaration moved to another container is drawn where that revision puts it. A row is looked up
 * by its entity's ID, never its change's, which need not be the same.
 */
export function rowSection(
  row: EntityChange<Entity>,
  sections: {before: ReadonlyMap<string, SectionId>; after: ReadonlyMap<string, SectionId>},
  side: 'before' | 'after' | undefined,
): SectionId {
  const shownSide = () => {
    if (side && row[side]) return side
    return row.after ? 'after' : 'before'
  }
  const shown = shownSide()
  const entity = row[shown]
  return (entity && sections[shown].get(entity.id)) ?? 'declarations'
}

/**
 * A section's title and subject: Routes (`route`), Security schemes (`credential`), and the other declarations
 * (`symbol`), called Components when they are all an OpenAPI document's.
 */
export function apiSection(id: SectionId, entities: readonly Entity[]): ApiSection {
  if (id === 'routes') return {id, title: 'Routes', icon: 'route'}
  if (id === 'security') return {id, title: 'Security schemes', icon: 'credential'}
  const components = entities.length > 0 && entities.every(entity => componentKinds.has(entity.kind))
  return {id, title: components ? 'Components' : 'Declarations', icon: 'symbol'}
}
