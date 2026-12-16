// The database renderer's named numbers (see tools/scripts/constants-rule.mjs).

/**
 * The proportions, width to height, a wrapped schema aims for (`wrapRanks`): a desktop stage's (16:10), so fitting the
 * whole schema to such a stage draws it as large as the stage allows in both directions, and a snapshot of it is about
 * a screen's shape rather than a strip.
 */
export const wrappedAspect = 16 / 10

/** How finely `wrapRanks` settles a wrapped grid's height, CSS px: far finer than a card, so the grid it settles on is the nearest one. */
export const heightPrecision = 1

/** Where a crossing link runs in its slot of a rank's crossing band, as a share of the slot's height: its middle. */
export const slotMiddle = 0.5

/**
 * The size of the smallest text a card draws before the probe measures it (`defaultChrome.smallestText`), CSS px:
 * styles.css's `--projections-font-size-xs`.
 */
export const smallestTextPx = 12

// diff-start.ts

/** Room left above and beside the change a diff opens on, CSS px. */
export const diffStartMargin = 16

// fading.ts

/** Below this, an item is invisible and omitted from the frame. */
export const VISIBLE = 1e-6

// link-geometry.ts

/**
 * The widest a link turns: the room between ranks (`schemaMetrics.rankGap`) keeps a gap's S turns to about 22, and a
 * gutter lane's corners take up to this. Wider than the graphs' `routeRadius`, which keeps their layers close.
 */
export const linkRadius = 28

// links.ts

/** How far beside its card a link from a table to itself loops out, CSS px. */
export const selfLoop = 20
/** Room along a gap below which a link's S fades (fully gone at half of it): a table moving into a gap never bends a link backwards. */
export const turnRoom = 32
/** Least distance from a link's port to its row's top or bottom, when several links meet one row on one side. */
export const rowPortInset = 6

// schema.ts

/**
 * Geometry shared with styles.css: 38px headers, 32px rows. A card is the kit's frame, bordered: the header's 38 include
 * its top edge, and its rows lie inside its edges, so its height adds its bottom edge (the sizer's `edge`).
 */
export const schemaMetrics = {
  header: 38,
  row: 32,
  /**
   * Room between ranks for a link's tail stub, two turns of about 22 (short of the view's `linkRadius`, so measured
   * card widths keep their share of a narrow frame) and its arrowhead's lead-in.
   */
  rankGap: 66,
  tableGap: 24,
  lane: 12,
  /** The innermost lane's distance from the cards: an arrowhead's lead-in and a turn. */
  gutterPad: 22,
  minCard: 196,
  maxCard: 300,
  maxStackedCard: 380,
  waypoint: 12,
  clearance: 6,
  /** The widest a card grows to show its text on one line, when the frame has room; beyond it, text wraps. */
  maxContentCard: 440,
} as const

// tags.tsx

export const tagLimit = 500
/** A pill wider than this never grows its line: the frame scrolls rather than squeezing it. */
export const resizeHysteresis = 16
/** Most characters each value of a tag's change shows in the diff; the details have it whole. */
export const tagValueLimit = 24

// text.ts

/** Line heights and paddings that size rows and headers (styles.css). */
export const textMetrics = {
  /** A row's text line and its vertical padding: one line is a 32px row, each further line adds one more. */
  line: 16,
  rowPad: 8,
  /** A one-line header, and a wrapped header's name line and padding (the kind and status get a line of their own). */
  header: 38,
  headerLine: 18,
  headerPad: 8,
  /**
   * Room a card keeps spare beyond what its text measures, and a row or header that holds its parts side by side, so a
   * rounding difference between measuring and painting never wraps them. Lines the layout breaks text into keep none:
   * each is drawn as a line of its own.
   */
  slack: 2,
} as const

// view.tsx

/** How long cards, rows and links move to a new layout of the schema. */
export const moveMs = 320

// links-view.tsx

/** The least opacity at which a table is an obstacle links keep clear of: drawn more than half in, as the kit's cards. */
export const obstacleOpacity = 0.5

// interpolate.ts

/** While rows that change order fade, the others slide between these shares of the way: from a quarter in, over half of it. */
export const slideStart = 0.25
export const slideSpan = 0.5
/** A row that changes order fades out over this first share of the change and back in over the same last share. */
export const jumpFadeSpan = 0.25

// row-parts.tsx, table.tsx

/** Half a CSS pixel: a height within this of a measure is that measure, apart from layout's rounding (as the kit's). */
export const pixelTolerance = 0.5

// diff-links.ts

/** A link's last bend before its end: its second-to-last point. */
export const lastBend = -2
/** Points in a route that runs along a gutter lane: its two ends and the lane's two turns. */
export const laneRoutePoints = 4

// fading.ts

/**
 * A link drawn another way in the next stage, that no morph carries, fades out over this first share of the move and in
 * over the same last share.
 */
export const redrawFade = 0.35

// link-geometry.ts

/** Points closer than this are one: no straight piece is drawn between them. */
export const pointEpsilon = 0.01
/** A quarter circle's cubic handles, as a share of its radius. */
export const quarterCircleHandle = 0.5523
/** Points a cubic segment adds past its start: two handles and its end. */
export const cubicPoints = 3

// links-view.tsx

/** A link's stroke weight, as the kit's edge paint takes it. */
export const linkWeight = 1.5

// links.ts

/** Columns past its loop a self link's arrowhead takes to the right of its card. */
export const selfLoopClearance = 4

// link-morph.ts

/**
 * Room along the axis, CSS px, a growing S needs before it bends: below it the S runs straight out of its end (the
 * kit's `sTurn` draws no S in under 2), and its bend grows with its room beyond it.
 */
export const growingBendRoom = 4

// morph-clearance.ts

/** The fewest frames a morph is checked at, evenly through its move: each must keep the link clear of every card. */
export const morphSamples = 32
/**
 * How far, CSS px, any point of a morphing route may move relative to a card between two checked frames, and how far
 * apart along the route each frame is sampled: every card but the link's own is checked grown by this, so nothing the
 * route passes through between two samples can reach a card.
 */
export const morphStep = 4
/** How far inside its own two cards' edges, CSS px, a morphing route may not pass: its ports sit on the edges themselves. */
export const morphClearance = 1

// measure.tsx

/** A status part's icon and the space before its word, in ems: 1em square, then 0.3em. */
export const statusIconEms = 1.3
/** The theme tokens' default sizes, CSS px, where a token doesn't resolve: the status gap, a label's padding and space-1. */
export const tokenFallbacks = {statusGap: 8, labelPaddingX: 7, space1: 4}

// tags.tsx

/** A renamed tag's label crossfades over this window of its own change. */
export const renameFade = [0.1, 0.9] as const

// text.ts

/** A card's chrome before it is measured (tests, server rendering), CSS px. */
export const chromeEstimate = {
  headerPad: 12,
  headerGap: 12,
  headerIcon: 22,
  statusIcon: 15.6,
  statusGap: 8,
  rowPadLeft: 8,
  rowPadRight: 12,
  rowGap: 8,
  marker: 21,
  glyph: 16,
  pillPad: 16,
  valueGap: 4,
}
/** The text estimate's font sizes, CSS px: a name's or column's, then the rest. */
export const estimateFont = {large: 14, small: 12}
/** Ems a character advances in the text estimate: kind and status words, then names and data. */
export const estimateAdvance = {words: 0.6, names: 0.62}
/** Space between stacked pills (a rename's old and new names, a value's two sides), CSS px. */
export const pillStackGap = 4

// view-size.ts

/** The width a schema is laid out for before its view is measured, CSS px. */
export const unmeasuredWidth = 1100

// view.tsx

/** The fewest painted frames a move spans, however long each takes. */
export const moveFrames = 8
/** The power of the move's ease-out: cubic. */
export const moveEasePower = 3
/** The least opacity at which a card counts toward where a view opens. */
export const openingOpacity = 0.01
