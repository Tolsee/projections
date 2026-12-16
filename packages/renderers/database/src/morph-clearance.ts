// Whether a morph (see `link-morph.ts`) keeps its link clear of the cards in every frame of its move.
import {sampleSpline} from '@githubnext/projections-renderer-kit'
import {lerpBox} from './fading.js'
import {linkRoute} from './link-geometry.js'
import {blendAt, drawnRoute, lerpPoint, morphAt, type LinkMorph} from './link-morph.js'
import type {SchemaBox, SchemaLayout, SchemaPoint} from './schema.js'
import {morphClearance, morphSamples, morphStep} from './constants.js'

const inside = (point: SchemaPoint, box: SchemaBox) =>
  point.x > box.x && point.x < box.x + box.width && point.y > box.y && point.y < box.y + box.height

/** How far apart two points are along both axes together: at least as far as the straight distance. */
const travelOf = (a: SchemaPoint, b: SchemaPoint) => Math.abs(b.x - a.x) + Math.abs(b.y - a.y)

/** The box around a spline's points and handles, which holds the whole curve. */
function hullOf(spline: readonly SchemaPoint[]): SchemaBox {
  const xs = spline.map(point => point.x),
    ys = spline.map(point => point.y)
  const [x, y] = [Math.min(...xs), Math.min(...ys)]
  return {x, y, width: Math.max(...xs) - x, height: Math.max(...ys) - y}
}

/**
 * Whether two boxes meet, touching included: a card a route's hull doesn't reach can't hold any of it, and one it only
 * touches is still sampled against, so rounding never culls a card that should be checked.
 */
const overlaps = (a: SchemaBox, b: SchemaBox) =>
  a.x <= b.x + b.width && b.x <= a.x + a.width && a.y <= b.y + b.height && b.y <= a.y + a.height

/** A box grown by `margin` on every side (shrunk, when it is negative, never past its middle). */
function grown(box: SchemaBox, margin: number): SchemaBox {
  const width = Math.max(0, box.width + 2 * margin),
    height = Math.max(0, box.height + 2 * margin)
  return {x: box.x + (box.width - width) / 2, y: box.y + (box.height - height) / 2, width, height}
}

/**
 * Whether every frame of a morph keeps the link out of every card both stages lay out (a card only one stage has is
 * hidden while the cards move), its ports where the cards are.
 *
 * Frames are checked so closely that no point of the route moves more than `morphStep` relative to any card between
 * two checks, and each checked route is sampled at most `morphStep` apart along its length. So every point the route
 * passes through between two checks lies within `morphStep` of a sampled point; a check that keeps the sampled points
 * that far from every card therefore keeps the whole move clear, corners included, however long it is. The link's own
 * two cards are checked without that margin: its ports sit on their edges and move with them. Only cards the route's
 * hull reaches are sampled against.
 */
export function morphStaysClear(
  morph: LinkMorph,
  layouts: readonly [SchemaLayout, SchemaLayout],
  self: boolean,
  ends: readonly string[],
): boolean {
  const [a, b] = layouts
  const shared = [...a.tables].flatMap(([id, box]) => {
    const other = b.tables.get(id)
    return other ? [{box, other, margin: ends.includes(id) ? -morphClearance : morphStep}] : []
  })
  const {mode, sides} = morph.from
  const pointsAt = (mix: number) => {
    const start = lerpPoint(morph.from.start, morph.to.start, mix),
      end = lerpPoint(morph.from.end, morph.to.end, mix)
    const {route, tracks} = morphAt(morph, mix, start, end)
    return {points: [start, ...drawnRoute(route, mode, self, start, end), end], tracks}
  }
  // Every point of the padded drawing moves monotonically between its two stages (a lerp, or a growing crossing's
  // clamped rise), so its whole path is no longer than the distance between its two ends along both axes.
  const paddedAt = (mix: number) => {
    const start = lerpPoint(morph.from.start, morph.to.start, mix),
      end = lerpPoint(morph.from.end, morph.to.end, mix)
    return [start, ...drawnRoute(blendAt(morph, mix, start, end).route, mode, self, start, end), end]
  }
  const [first, last] = [paddedAt(0), paddedAt(1)]
  const routeTravel = Math.max(0, ...first.map((point, index) => travelOf(point, last[index] ?? point)))
  const cardTravel = Math.max(
    0,
    ...shared.map(({box, other}) => travelOf(box, other) + Math.abs(other.width - box.width) + Math.abs(other.height - box.height)),
  )
  const samples = Math.max(morphSamples, Math.ceil((routeTravel + cardTravel) / morphStep))
  for (let sample = 1; sample < samples; sample++) {
    const mix = sample / samples
    const {points, tracks} = pointsAt(mix)
    const spline = linkRoute({points, sides, tracks, shape: mode === 'stack' || self ? 'orthogonal' : 'curved'})
    const hull = hullOf(spline)
    const near = shared.map(({box, other, margin}) => grown(lerpBox(box, other, mix), margin)).filter(box => overlaps(box, hull))
    if (near.length && sampleSpline(spline, morphStep).some(point => near.some(box => inside(point, box)))) return false
  }
  return true
}
