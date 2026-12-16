import {arrowHeadReach} from '@githubnext/projections-renderer-kit'
import {anchorY} from './geometry.js'
import {lerp, redrawPresence, smooth, VISIBLE} from './fading.js'
import type {FrameLink, FrameTable} from './frame.js'
import {sideX, turnRoom, type LinkShape} from './links.js'
import {drawnRoute, linkMorph, morphAt, type LinkMorph} from './link-morph.js'
import {morphStaysClear} from './morph-clearance.js'
import type {SchemaPoint} from './schema.js'
import {nearest, type Placed, type Stage, type Staged} from './interpolate.js'
import {showsAfter} from '@githubnext/projections-renderer-sdk/crossover'
import {presenceStatus} from '@githubnext/projections-renderer-kit/policy'

/** A link's drawing at this frame: how present it is, its sides and ports, and its waypoints between the frame's ports. */
interface Drawing {
  sides: FrameLink['sides']
  ports: LinkShape['ports']
  presence: number
  /** Its waypoints and tracks between the frame's ports, and which S's grow out of an end (see `morphAt`). */
  at: (start: SchemaPoint, end: SchemaPoint) => {route: readonly SchemaPoint[]; tracks: number[]; growing: ReadonlySet<number>}
}

const noRuns: ReadonlySet<number> = new Set()
const still = (shape: LinkShape, presence = 1): Drawing => ({
  sides: shape.sides,
  ports: shape.ports,
  presence,
  at: () => ({route: shape.route, tracks: shape.tracks, growing: noRuns}),
})

/** The morph between two stages' drawings of a link, if one keeps it clear of the cards throughout; worked out once. */
function morphBetween(staged: Staged, key: string, from: number, to: number, self: boolean): LinkMorph | undefined {
  const id = `${key}\u0000${from}\u0000${to}`
  if (!staged.morphs.has(id)) {
    const a = staged.shapes.get(key)?.[from],
      b = staged.shapes.get(key)?.[to]
    const morph = a && b ? linkMorph(a, b) : undefined
    const link = staged.models[from]?.links.find(item => item.key === key)
    const ends = link ? [link.dependent, link.principal] : []
    const clear = morph && morphStaysClear(morph, [staged.layouts[from]!, staged.layouts[to]!], self, ends)
    staged.morphs.set(id, clear ? morph : null)
  }
  return staged.morphs.get(id) ?? undefined
}

/** A link's drawing at this frame: moving with the cards, morphing between two drawings, or redrawn. */
function linkDrawingAt(staged: Staged, key: string, self: boolean, {from, to, mix}: Stage): Drawing | undefined {
  const a = staged.shapes.get(key)?.[from],
    b = staged.shapes.get(key)?.[to]
  if (a && a.signature === b?.signature) {
    // Drawn the same way in both stages: waypoints and tracks move with the cards.
    const route = a.route.map((point, index) => ({x: lerp(point.x, b.route[index]!.x, mix), y: lerp(point.y, b.route[index]!.y, mix)}))
    const tracks = a.tracks.map((track, index) => lerp(track, b.tracks[index] ?? track, mix))
    return {
      sides: a.sides,
      ports: {from: lerp(a.ports.from, b.ports.from, mix), to: lerp(a.ports.to, b.ports.to, mix)},
      presence: 1,
      at: () => ({route, tracks, growing: noRuns}),
    }
  }
  const morph = a && b ? morphBetween(staged, key, from, to, self) : undefined
  if (a && b && morph) {
    // On the same sides, through other waypoints: one drawing morphs into the other, present throughout.
    return {
      sides: a.sides,
      ports: {from: lerp(a.ports.from, b.ports.from, mix), to: lerp(a.ports.to, b.ports.to, mix)},
      presence: 1,
      at: (start, end) => morphAt(morph, mix, start, end),
    }
  }
  // Drawn another way: the old drawing fades out as the cards start to move and the new one fades in as they settle.
  if (a && b) return still(showsAfter(mix) ? b : a, redrawPresence(mix))
  const shape = a ?? b ?? nearest(staged, from, index => staged.shapes.get(key)?.[index])
  return shape && still(shape)
}

/** A drawing is only as present as its turns have room: it fades before a moving table closes a gap it turns in. */
function turnFit(points: readonly {x: number}[], sides: FrameLink['sides'], growing: ReadonlySet<number>): number {
  const axis = sides[0] === 'left' ? -1 : 1
  let room = Infinity
  for (let index = 0; index + 1 < points.length; index += 2) {
    // An S growing out of an end bends only once it has room (see `morphAt`).
    if (growing.has(index / 2)) continue
    room = Math.min(room, (points[index + 1]!.x - points[index]!.x) * axis - (index + 2 === points.length ? arrowHeadReach : 0))
  }
  return smooth((room - turnRoom / 2) / (turnRoom / 2))
}

/** Every visible link at this frame, between its rows' places, on its drawing. */
export function frameLinks(staged: Staged, t: number, stage: Stage, tables: readonly FrameTable[], placed: Placed): FrameLink[] {
  const {models, last, mode, linkKeys, linkFade} = staged
  const {from, to} = stage
  const {boxes, tops, headers, columnOpacity} = placed
  const linkOf = (index: number, key: string) => models[index]!.links.find(link => link.key === key)
  const tableOpacity = new Map(tables.map(table => [table.change.id, table.opacity]))
  const links: FrameLink[] = []
  for (const key of linkKeys) {
    const link = linkOf(to, key) ?? linkOf(from, key) ?? nearest(staged, from, index => linkOf(index, key))!
    const endpoints = [
      tableOpacity.get(link.dependent) ?? 0,
      tableOpacity.get(link.principal) ?? 0,
      link.dependentColumn === undefined ? 1 : (columnOpacity.get(link.dependentColumn) ?? 0),
      link.principalColumn === undefined ? 1 : (columnOpacity.get(link.principalColumn) ?? 0),
    ]
    const opacity = Math.min(linkFade.get(key)!(t), ...endpoints)
    if (opacity <= VISIBLE) continue
    const source = boxes.get(link.dependent)!,
      target = boxes.get(link.principal)!
    // A link meets a row's (or header's) first line, however tall the row grows.
    const fromY = anchorY(
      source,
      link.dependentColumn === undefined ? undefined : tops.get(link.dependentColumn),
      headers.get(link.dependent)!,
    )
    const toY = anchorY(
      target,
      link.principalColumn === undefined ? undefined : tops.get(link.principalColumn),
      headers.get(link.principal)!,
    )
    const self = link.dependent === link.principal
    const drawing = linkDrawingAt(staged, key, self, stage)
    let linkOpacity = opacity * (drawing?.presence ?? 0)
    if (!drawing || linkOpacity <= VISIBLE) continue
    const sides = drawing.sides
    // Each end at its place in its row's spread of ports (see `linkPortOffsets`).
    const start = {x: sideX(source, sides[0]), y: fromY + drawing.ports.from}
    const end = {x: sideX(target, sides[1]), y: toY + drawing.ports.to}
    const {route, tracks, growing} = drawing.at(start, end)
    const points = [start, ...drawnRoute(route, mode, self, start, end), end]
    if (!self && mode === 'columns') {
      const fit = turnFit(points, sides, growing)
      if (linkOpacity * fit <= VISIBLE) continue
      linkOpacity *= fit
    }
    const first = models[0]!.links.some(item => item.key === key),
      final = models[last]!.links.some(item => item.key === key)
    links.push({
      ...link,
      shape: mode === 'stack' || self ? 'orthogonal' : 'curved',
      points,
      sides,
      tracks,
      opacity: linkOpacity,
      status: presenceStatus(first, final),
    })
  }
  return links
}
