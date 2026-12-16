// The VS Code extension's numbers, each named once: the backend's HTTP statuses it acts on, and how often and how much
// it asks the backend for.

/** The backend answered the request. */
export const statusOk = 200
/** The backend accepted a job or run, which goes on after it answers (`POST /api/jobs`, `POST /api/sweep`). */
export const statusAccepted = 202

/** How long a comparison job's poll waits between asking for its state, in milliseconds. */
export const jobPollMs = 300

/** The most projections a recent-commits run checks, which keeps it bounded in a repository with many. */
export const recentProjectionsLimit = 50
/** How many of the latest commits a recent-commits run checks. */
export const recentCommitsChecked = 10
/** How long a recent-commits run's poll waits between asking for its progress, in milliseconds. */
export const recentPollMs = 500
/** How much of a refused start's body the error quotes, in characters. */
export const refusalExcerptLength = 300
/** The backend refused a write because what it would replace changed since it was read. */
export const statusConflict = 409
/** The backend doesn't serve the endpoint (an older backend, or another mode). */
export const statusNotFound = 404
/** HTTP's success statuses: 200 and up, below 300. */
export const statusSuccess = {from: 200, below: 300}

/** Milliseconds in a second, for durations said in seconds. */
export const msPerSecond = 1000
/** Bytes in a mebibyte, for sizes said in MiB. */
export const bytesPerMib = 1024 * 1024
/** What a fraction is multiplied by to read as a percentage, as VS Code's progress increments are. */
export const percentScale = 100
/** How many hex digits of a commit the extension shows as a revision's short name. */
export const shortCommitDigits = 8
/** An ISO 8601 date's length, `YYYY-MM-DD`: the date part of a timestamp. */
export const isoDateLength = 10
/** The longest backend API path a message may carry. */
export const maxApiPath = 4096
/** Random bytes in a webview's content security policy nonce. */
export const nonceBytes = 18
/** How long a test waits, ms, for the workbench to take a value the extension host sends on its next tick. */
export const nextTickMs = 200
/** The longest a test-only hold on the backend (`PROJECTIONS_TEST_HOLD_BACKEND_MS`, a job's) lasts, ms. */
export const maxTestHoldMs = 60_000

// bridge.ts

/** How long a change subscription waits before answering that nothing changed, as `GET /api/changes` does. */
export const changeWaitMs = 20_000

// bridge/responses.ts

/**
 * The largest backend response the bridge relays (an extraction or comparison document, base64 comparator rules): as
 * much as the CLI's `serve --stdio` answers, a comparison of two extractions at the 128 MiB that
 * `execution.maxOutputBytes` may allow, and room around it. A body this large still fits a JavaScript string.
 */
export const maxResponseBytes = 336 * bytesPerMib
/** How much of a refused response's body the bridge relays, in characters. */
export const refusedBodyQuoted = 2048
/** How much of an unavailable custom renderer's response an error quotes, in characters. */
export const rendererErrorQuoted = 1024

// choices/recent.ts, choices/status-names.ts

/** How many hex digits of a commit a recent change's name shows: Git's default abbreviation. */
export const recentShortCommit = 7
/** The most recent commits that change a projection the Viewing view lists. */
export const recentLimit = 10
/** How long a commit subject (a bookmark, a recent change) may be in the status bar before it is cut with "…". */
export const subjectLimit = 24
/** How long each side's name may be in a two-revision comparison. */
export const refLimit = 20

// commands/part.ts, projection-sources.ts

/** The most files a workspace search for comparator or scenarios files returns. */
export const filesFound = 50

// comparator-tests/parse.ts

/** How much of a refused comparator run's body an error quotes, in characters. */
export const refusedRunQuoted = 1024

// definition.ts, definition/tree-item.ts

/** How long, ms, the definition view waits for edits to settle before it updates. */
export const definitionUpdateMs = 50
/** The most characters of an extraction the output channel prints; a longer one is cut with "…". */
export const extractionPrinted = 500_000
/** How many trailing segments of a renderer's path its tree item shows. */
export const rendererPathSegments = 2

// develop-model.ts

/** The longest a bookmark's file name stem may be. */
export const bookmarkStemLength = 90
/** The longest a bookmark's title may be. */
export const bookmarkTitleLength = 1000

// edits.ts

/** Where a path starts on a line of `git status --porcelain`: after its two status letters and a space. */
export const porcelainPathStart = 3

// environment.ts, environment-model.ts

/** How many of a failed preparation's last log lines the output channel shows. */
export const logTailLines = 20
/** How long, ms, preparing an environment waits between asking for its progress. */
export const preparePollMs = 300

// extension.ts

/** Opening the same projection again within this many ms is the same open, a double click. */
export const repeatOpenMs = 500

// folder-model.ts

/** How long, ms, the folder waits for changes to settle before it refreshes. */
export const folderRefreshMs = 300
/** How many change records a folder keeps, the oldest dropped first. */
export const keptRecords = 500

// labels.ts

/** Seconds in a minute, minutes in an hour, hours in a day and days in a week, month and year, for ages said in words. */
export const secondsPerMinute = 60
export const minutesPerHour = 60
export const hoursPerDay = 24
export const daysPerWeek = 7
export const daysPerMonth = 30
export const daysPerYear = 365
/** An age is said in days below this many days, then in weeks below `weeksBelowDays`, then in months, then years. */
export const daysBelow = 14
export const weeksBelowDays = 60

// language-model-tools/open-projection.ts, language-model-tools/view-tools.ts

/** How long, ms, a tool waits for a projection's tab to open, and between looking. */
export const tabOpenWaitMs = 20_000
export const tabOpenPollMs = 100
/** How long, ms, a tool waits for the comparison's modes to be known, and between asking. */
export const modeWaitMs = 15_000
export const modePollMs = 250
/** How long, ms, the refresh tool waits for a refresh to finish, and between asking. */
export const refreshWaitMs = 120_000
export const refreshPollMs = 500

// onboarding.ts

/** How many of the latest onboarding previews are kept. */
export const keptPreviews = 8

// new-projection/wizard.ts

/** The most output the CLI may write when the wizard runs it. */
export const wizardOutputBytes = 32 * bytesPerMib

// panels/inspector-webview.ts

/** The most messages a page may send before its backend is bound; more are dropped (a page sends a handful). */
export const queuedMessages = 1000
/** The longest text a page may ask the extension to copy. */
export const maxCopiedText = 4 * bytesPerMib
/** How many hex digits of a checked commit the copy prompt shows. */
export const promptShortCommit = 12
/** How long, ms, a control call waits for the page by default. */
export const controlTimeoutMs = 30_000

// panels/projection-tab/facts.ts, panels/projection-tab/freshness.ts, panels/projection-tab/kept.ts

/** How long, ms, the tab asks the page what it shows before going without. */
export const pageAnswerMs = 5_000
/** How often, ms, an observation's age is shown again as it grows. */
export const ageRefreshMs = 60_000
/** How many job starts a tab remembers, the oldest forgotten first. */
export const rememberedJobs = 64
/** How many tabs' kept results are kept, least recently kept dropped first. */
export const keepLimit = 8

// projections/definition-entry.ts

/** How far past a key's closing quote, in characters, a colon is looked for. */
export const keyColonLookahead = 32

// protocol.ts

/** The longest path a webview message may name. */
export const maxMessagePath = 1024

// row-status.ts

/** The largest count a badge shows; a larger one reads as this and a plus. */
export const badgeMax = 9

// rules-language.ts, rules-service.ts, rules-worker.ts

/** How long typing pauses before a comparator file is checked again. */
export const diagnosticsDelayMs = 300
/** How long, ms, the rules language service may take to answer by default. */
export const rulesDeadlineMs = 5000
/** The rules editor's answer packs its start (the high 32 bits) and length (the low 32 bits) into one 64-bit number. */
export const packedBits = 64
export const packedHalfBits = 32n
export const lowHalfMask = 0xffff_ffffn

// runner.ts, runner/cli.ts, runner/rpc.ts

/** How much of an unsupported protocol answer, or a backend line that isn't JSON, a message quotes, in characters. */
export const unexpectedQuoted = 200
/** How long, ms, `projections serve` may take to start by default. */
export const serveStartMs = 20_000
/** How long, ms, `projections serve` has to stop after its input closes before it is killed. */
export const serveStopMs = 3000
/** The file mode the extension gives the CLI it installs: readable and executable by all, writable by its owner. */
export const executableMode = 0o755

// status-bar.ts

/** The status bar item's priority among the items on its side: higher is further left. */
export const statusBarPriority = 50

// test-items.ts

/** How much each check status weighs when an item's steps combine: the worst decides. */
export const checkStatusRank = {fail: 3, warn: 2, pass: 1, skip: 0} as const

// testing.ts, testing/tree.ts

/** How long, ms, the test tree waits for changes to settle before it refreshes. */
export const testRefreshMs = 250
/** How many digits a test item's sort key has, so items sort in their order. */
export const sortKeyDigits = 4

// updates.ts

/** How many pairs' summaries are kept for each projection by default. */
export const keptPairSummaries = 8

// viewing/pull-requests.ts

/** How long, ms, a branch's pull request is known before it is looked up again. */
export const pullRequestKnownMs = 300_000

// webview/driving.ts, webview/main.ts, webview/probe.ts, webview/report.ts, webview/tab-state.ts

/** The most elements a test's query lists, and the characters of each one's text. */
export const listedElements = 200
export const elementText = 500
/** How long, ms, a test waits for a card's anchor after hovering it, and between looking. */
export const anchorWaitMs = 2000
/** How often, ms, the page looks again while it waits (for an anchor, for the Inspector, for a paint). */
export const pagePollMs = 100
/** How long, ms, a command waits for the Inspector to be shown and its definitions loaded. */
export const inspectorWaitMs = 30_000
/** The characters of the summary bar's text a probe sample keeps. */
export const probedBarText = 120
/** The most distinct frames the probe keeps. */
export const probedFrames = 2000
/** How long, ms, the probe samples the page by its timer, for what appears by a CSS delay rather than a mutation. */
export const probeTimerMs = 30_000
/** How often, ms, the page reports its summary and keeps its state. */
export const reportMs = 500
/** How long, ms, the page waits for the extension to restore its tab state. */
export const restoreWaitMs = 5000

/** A structural rules problem's range end: past any line's end, which VS Code clamps to the line, so it underlines the rest of it. */
export const problemLineEnd = 10_000
