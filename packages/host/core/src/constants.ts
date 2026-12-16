// Host-wide constants: named sizes, thresholds, limits and timings (docs/maintainers/linting.md#rules-of-our-own), grouped
// by the module that uses them.

/**
 * How far, CSS px, the size a renderer reports its frame was painted at may be from the size the host laid the frame
 * out at and still be that size: the host lays frames out in fractions of a pixel, and a document's viewport is whole.
 */
export const frameSizeTolerance = 1

// app-theme.ts

/** The contrast steps between stacked surfaces, as the token set's defaults have them. */
export const raisedStep = 1.1
export const headerStep = 1.12
export const insetStep = 1.03
/** The contrast text keeps against the surfaces it sits on: WCAG's AA minimum for body text. */
export const textContrast = 4.5
/** The contrast subtle text, edges, focus rings and chart colors keep: WCAG's minimum for non-text interface components. */
export const edgeContrast = 3
/** In light mode, a white card reads as a step above a tinted stage from this contrast with it, short of `raisedStep`. */
export const whiteCardContrast = 1.04
/** How much of the muted text subtle text keeps, mixed with the background. */
export const subtleMix = 0.75
/** How far a border the app doesn't draw is mixed from the background toward the text. */
export const borderMix = 0.15
/** How many times a fill is made more translucent before it is kept as it is, and how much opacity it keeps each time. */
export const fillFadeTries = 20
export const fillFade = 0.8
/** The opacity of a muted border, of the accent's muted fill, and of its highlight in dark and light mode. */
export const mutedBorderAlpha = 0.7
export const accentMutedAlpha = 0.15
export const highlightAlpha = {dark: 0.3, light: 0.2}
/** How many categorical chart colors the token set has (`chart-1` to `chart-16`). */
export const chartColors = 16
/** A surface steps toward a color this much at a time, and at most this far (a quarter of the way), to reach its contrast. */
export const surfaceStepIncrement = 0.01
export const surfaceStepLimit = 0.25

// attribution.ts

/** At most this many configuration files are named in an attribution notice (`attributionNotices`); the rest are counted. */
export const attributionNamedFiles = 5
/** A configuration file is named in an attribution notice only when its path is at most this many UTF-8 bytes. */
export const attributionNamedPathBytes = 256
/** Versions are named in an attribution notice only when each is at most this many UTF-8 bytes. */
export const attributionNamedVersionBytes = 64

// color.ts

/** The largest value an sRGB channel has: white's, and an opaque alpha's on a 0–255 scale. */
export const channelMax = 255
/** Hex colors are written in base 16; a short one (`#rgb`, `#rgba`) has at most 4 digits, and `#rrggbbaa` 8. */
export const hexRadix = 16
export const shortHexDigits = 4
export const hexWithAlphaDigits = 8
/** A color's channels: red, green and blue, then alpha (the fourth, its index the count of the others). */
export const colorChannels = 3
export const colorChannelsWithAlpha = 4
/** What a percentage is divided by to read as a fraction. */
export const percentScale = 100
/** sRGB's transfer function, as WCAG 2 linearizes a channel: below the threshold a straight line, above it a power curve. */
export const srgbLinearThreshold = 0.03928
export const srgbLinearSlope = 12.92
export const srgbGammaOffset = 0.055
export const srgbGamma = 2.4
/** WCAG 2's relative luminance weights of the linear red, green and blue channels. */
export const luminanceWeights = {r: 0.2126, g: 0.7152, b: 0.0722}
/** WCAG 2 adds this to each luminance in a contrast ratio, for the light a screen reflects. */
export const contrastFlare = 0.05
/** How many steps `ensureContrast` takes from a color toward its target, the first that reaches the contrast kept. */
export const contrastSteps = 20
// comparison-session.ts, projection/settings-store.ts

/** Where the swipe divider starts, unless the embedder sets `initialSwipePosition`: halfway across. */
export const defaultSwipePosition = 0.5

// context-items.ts

/** At most this many context items are kept for each change by default (`changeContextItems`). */
export const contextItemLimit = 20

// detail-card/focus.ts

/** For this long after a key press, a selection counts as made with the keyboard, and focus moves to its card. */
export const keyboardSelectionMs = 1000

// details.ts

/** The most of each list `rowDetails` returns by default: changed fields, evidence locations and connections per direction. */
export const rowDetailLimits = {fields: 12, evidence: 6, connections: 6} as const

// fit-plan/choose.ts

/** A more spacious plan is chosen again only once the bar is this much wider than that plan needs, so it doesn't flicker. */
export const toolbarHysteresis = 24

// frame.ts

/** How long a frame waits for a `rendered` acknowledgement before sending a newer progress anyway, by default. */
export const progressAcknowledgementMs = 1000

// frame/admission.ts

/** A renderer still sending past the rate limit after this many seconds' worth of messages has been dropped is stopped. */
export const floodSeconds = 10
/** The height requests kept to spot a feedback loop: those within this long of the latest, at most this many. */
export const heightWindowMs = 1000
export const recentHeights = 8
/**
 * A height that returns to one requested before the last two requests (A, B, A) is a feedback loop: the latest
 * request and the one before it are left out of the comparison.
 */
export const loopSpan = 2

// frame/element.ts

/** How many random bytes a channel nonce has. */
export const nonceBytes = 24

// frame/lifecycle.ts

/**
 * How long after its document loads a renderer has to say it is ready before the frame counts its document as not the
 * renderer's (a page the embedding browser put there instead): a renderer says so as its script starts, before then.
 */
export const unansweredLoadMs = 1500

// loading.tsx

/** The height a renderer frame starts at before the renderer requests its own (`RendererFrame`). */
export const loadingStageHeight = 480

// modes.ts

/** Distance of the stacked connector's gutter from the panes' left edge. */
export const connectorGutter = 8

// pane-lifecycle.ts

/** How many of a renderer's latest error messages a pane keeps for its report. */
export const keptRendererErrors = 5

/**
 * How many of the host's frames a revealed renderer frame is shown under its pane's loading status before the status
 * leaves (`paneLifecycle`'s `presenting`). A browser doesn't render a frame while it's transparent, so a renderer's
 * paint acknowledgement then says nothing was drawn; shown, the frame is rendered in the next frame and presented in the
 * one after.
 */
export const revealPresentFrames = 2

/**
 * How long, ms, a revealed frame waits for those frames before its status leaves anyway: a safety net for a page that
 * runs no frames while it's visible. (A hidden page doesn't wait.) Long, since a busy page's frames can be slow.
 */
export const revealPresentFallbackMs = 5000

// playback.ts

/** How long animated playback holds at each comparison step end, at 1× speed. */
export const stepHoldMs = 1200
/** How long looping playback holds at each endpoint before it reverses, at 1× speed. */
export const endpointHoldMs = 600
/** Holds never get shorter than this, whatever the speed, so they stay perceptible. */
export const minimumHoldMs = 250
/** How close two playback positions must be to count as the same step stop or endpoint (`playback.ts`). */
export const playbackStopEpsilon = 1e-6
/**
 * Advancing playback takes at most this many iterations per stop (endpoints included), a bound a valid plan never
 * reaches: every iteration either consumes the remaining time or reaches a stop.
 */
export const advanceIterationsPerStop = 4
/** A single frame of playback reverses at the endpoints at most this many times: it never covers more than a few turns. */
export const maxFrameBounces = 8

// projection/create-projection.ts

/** How many reads one change may lead to (a report that changes the state is read again) before it is reported as not settling. */
export const settleRounds = 50

// projection/paint.ts, projection/playback-position.ts, projection/store.ts, ui/views.tsx

/**
 * Two progress values (0 to 1) this close count as the same: a rendered progress and the one asked for, or a
 * controlled progress and the one the slider shows. A progress at a step's end counts as that step's, not the next's.
 */
export const progressEpsilon = 1e-9

// projection/playback-lifecycle.ts

/** How far the playback position must move to count as moving, and how close it must be to an armed stop to reach it. */
export const playbackPositionEpsilon = 1e-9

// projection/settings-store.ts

/** The slowest and fastest playback speeds, as multipliers of 1× (`setSpeed` clamps to them). */
export const speedLimits = {min: 0.1, max: 10} as const

// projection/timing.ts

/** Default travel time per step at 1× speed, for renderers that declare no `pace`. */
export const stepDurationMs = 1500
/** The shortest default playback travel, so a comparison with few steps still reads. */
export const minimumDurationMs = 4500
/** The longest default playback travel: without a declared pace, and with one (`pace.stepMs`). */
export const maximumDurationMs = 20_000
export const maximumPacedDurationMs = 60_000
/** Playback travel at 1× speed is never shorter than this, whatever the host or definition asks. */
export const minimumTravelMs = 100
/** A position a key moves the slider to is rounded to a millionth, so repeated steps don't drift. */
export const keyProgressPrecision = 1e6
/** How far an arrow key moves a transition slider, and how far Page Up or Page Down does without steps. */
export const arrowKeyStep = 0.01
export const pageKeyStep = 0.1

// projections-pane.ts

/** The narrowest a page offers the projections pane at, CSS px: narrower, a pinned pane would crush the stage. */
export const paneMinWidth = 900
/** How much wider than `paneMinWidth` the page must grow before a pane it dropped comes back, CSS px: the toolbar's. */
export const paneHysteresis = 32

// revision-label.ts (and frame/admission.ts and frame/lifecycle.ts, for milliseconds)

/** Milliseconds in a second. */
export const msPerSecond = 1000
/** Seconds in each unit `revisionAge` counts in: a month is 30 days and a year 365, which is close enough for "ago". */
export const secondsPerMinute = 60
export const secondsPerHour = 60 * secondsPerMinute
export const secondsPerDay = 24 * secondsPerHour
export const secondsPerMonth = 30 * secondsPerDay
export const secondsPerYear = 365 * secondsPerDay

// running.ts

/** How long a job runs before its indicator shows. */
export const runningDelayMs = 300
/** How long the indicator stays once shown, however soon the job ends. */
export const runningMinimumMs = 400

// settings.ts

/** The slowest playback speed offered under "Playback". */
export const slowestSpeed = 0.5
/** A speed this close to an offered one counts as it. */
export const speedEpsilon = 1e-6

// stage/arrangement.ts

/** The other arrangement must fit the content this much larger before a stage switches to it, so it never flickers. */
export const arrangementHysteresis = 1.15
/**
 * The geometry `ProjectionStage` lays its panes out with (CSS px): label band, gaps and the stacked connector gutter.
 * `columnGap` is the gutter between left and right panes whose edge has no rule between them (`PaneEdge.between`);
 * with one, they meet at that 1px rule instead (`ruleGap`).
 */
export const paneGeometry = {band: 28, columnGap: 16, ruleGap: 1, rowGap: 20, gutter: 18}

// stage/body.tsx

/**
 * How far a pane chip sits from its pane's edge when the stage doesn't bleed: where renderers start their content, the
 * renderer kit's stage padding (`pk-stage`, `ContentView`) without a host `stage-inset`, so the chip's edge lines up
 * with the tables and cards under it.
 */
export const chipInset = 12

// stage/chip-text.tsx

/**
 * How much more readily a pane heading's subject gives up its width than its name: the subject is cut to nothing
 * before the name is cut at all (the name's share of the shrinking stays well under a layout unit until then).
 */
export const subjectShrink = 1_000_000

// stage/labels.tsx

/** `PaneLabel`'s inline padding, and so the gap between its heading's parts. */
export const labelPadding = 7
/** The chip's height and its gap below the frame's top edge, CSS px: as much as its inset at the side. */
export const chipHeight = 28
export const chipTop = 12
/** The chip's inline padding, CSS px, and so the gap between its heading's parts. */
export const chipPadding = 10

// stage/utility.tsx

/** How far the utility area sits from the stage's top, CSS px: as far as from its sides. */
export const utilityInset = 12
/**
 * How far it keeps from the stage's sides, CSS px: where renderers start their content (the kit's stage padding, as the
 * pane chips), so a bar as wide as the stage lines up with the tables and cards under it.
 */
export const utilitySide = 12

// theme-seed.ts

/** The longest seed accepted, as JSON text. */
export const themeSeedMaxLength = 4096

// github-theme.ts

/** GitHub's corner radii as renderer radius tokens: `borderRadius-small`, `-medium` and `-large`. */
export const githubRadii = {'radius-sm': '3px', radius: '6px', 'radius-lg': '12px'} as const

// app-theme.ts

/**
 * The chrome's base radius (`--pj-radius`) over the renderer `radius` token it is drawn from when a host sets one:
 * the chrome's controls are 0.8 of the base (theme.css), so they get the token's radius exactly.
 */
export const chromeRadiusPerToken = 1.25

// ui/about.tsx

/** How many hex digits of a comparator's digest the About text shows, after `sha256:`. */
export const shortDigestDigits = 12

// ui/detail-card/values.tsx

/** Values longer than this are shortened in a detail card to their first `shortValueKeep` characters and an ellipsis. */
export const longValue = 160
export const shortValueKeep = 157

// ui/filter-button.tsx

/** How long the filter field waits after losing focus before it collapses: until the click that moved focus has landed. */
export const filterCollapseMs = 300

// ui/pickers.tsx

/** How long a picker's control waits to get focus back after the pair it chose remounts the picker. */
export const pickerFocusMs = 2000

// ui/projections-pane.tsx

/** The pane's width, CSS px. */
export const paneWidth = 240
/** Its header's height, CSS px, with its bottom edge: the toolbar's row, so the two read as one band. */
export const paneHeaderHeight = 41

// ui/toolbar-layout.ts

/** The slider's minimum width, and the narrower minimum below `narrowToolbar`. */
export const sliderMinimum = {regular: 160, narrow: 120}
/** Below this toolbar width, CSS px, the slider keeps its narrower minimum. */
export const narrowToolbar = 480
/** In a second row, the slider spans at least this share of the row; a row that can't keep it holds less. */
export const playbackRowShare = 0.8

// ui/updating-chip.tsx

/** The gap between the chip and an overlay above it at the stage's top right, CSS px. */
export const updatingChipGap = 8

// ui/view/glass.ts

/** The glass's fill, as a share of its surface: muted text on it keeps at least 4.5:1 over a busy drawing. */
export const glassFill = 70

// ui/view/stage-foot.tsx

/** The foot's height with only the summary's row, CSS px: the bar's 28px (no rule above it) and the foot's edge above and below. */
export const summaryFootHeight = 30

// ui/view/toolbar-room.ts

/** The expanded filter field's width (`pj:w-56`) and the button it replaces. */
export const filterFieldWidth = 224
export const filterButtonWidth = 32

// ui/view/utility.tsx

/** The utility area's playback bar's height, CSS px: a 40px row (the 32px lens and its ring) inside a 1px edge. */
export const utilityBarHeight = 42
/** The widest the playback bar grows, CSS px: wider, a slider is harder to scrub, not easier. */
export const utilityBarWidest = 560
/** Below this room, CSS px, the bar keeps the play button and the slider and moves the steps and percent into its overflow. */
export const utilityBarCompactBelow = 440

// ui/views.tsx

/** How many items a view's list shows at first, and how many more each "Show more" adds. */
export const viewListPageSize = 100
