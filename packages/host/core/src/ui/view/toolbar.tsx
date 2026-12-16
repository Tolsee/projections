import {useRef, useState, type KeyboardEventHandler, type RefObject} from 'react'
import type {ProjectionController} from '../../projection.js'
import type {ComparisonMode} from '../../modes.js'
import {
  FilterButton,
  FullscreenButton,
  InfoButton,
  ModeSwitch,
  Playback,
  SettingsMenu,
  ShowAsChip,
  Toolbar,
  ToolbarRow,
  RegeneratedToggle,
  ScopeSwitch,
  VariedToggle,
  ZoomControls,
  featureOn,
  hasSettings,
  useViewFullscreen,
  type ProjectionFeatures,
  type ShowAsOptions,
  type ViewKind,
} from '../blocks.js'
import {useToolbarLayout, type ToolbarAction} from '../toolbar-layout.js'
import {fullscreenAllowed} from '../../fullscreen.js'
import {cn} from '../lib/utils.js'
import type {ProjectionViewProps} from './props.js'
import {ToolbarMore} from './toolbar-more.js'
import {filterFitsRow} from './toolbar-room.js'
import {SidesToolbar, sidesOf} from './toolbar-sides.js'

export interface ViewToolbarProps {
  projection: ProjectionController
  props: ProjectionViewProps
  view: ViewKind
  views: ViewKind[]
  onViewChange: (view: ViewKind) => void
  /** The whole view, which full screen shows. */
  root: RefObject<HTMLDivElement | null>
  /** The comparison modes the view offers. */
  modes: readonly ComparisonMode[]
  showModes: boolean
  showPlayback: boolean
  showZoom: boolean
  showVaried: boolean
  beforeLabel: string
  afterLabel: string
  /** Space toggles playback while the toolbar has focus. */
  space: KeyboardEventHandler | undefined
}

/**
 * The default view's toolbar. It is planned, never wrapped (toolbar-layout.ts): one row whose regions collapse in
 * priority order, and with playback a second row, playback's alone, with a full-width slider.
 */
export function ViewToolbar({
  projection: p,
  props,
  view,
  views,
  onViewChange: setView,
  root,
  modes,
  showModes,
  showPlayback,
  showZoom,
  showVaried,
  beforeLabel,
  afterLabel,
  space,
}: ViewToolbarProps) {
  const {comparing, renderer, mode} = p
  const features = props.features
  const on = (name: Exclude<keyof ProjectionFeatures, 'modes'>) => featureOn(features, name)
  const showFullscreen = on('fullscreen') && fullscreenAllowed(document)
  // The scope beside the mode: which part of the comparison, as the mode is how its revisions relate.
  const showScope = comparing && p.changesScope && on('changesOnly')
  const row = useRef<HTMLDivElement>(null)
  const {plan, sliderMin, sliderFitMin} = useToolbarLayout(
    row,
    {
      pair: typeof props.toolbarStart === 'function',
      modes: (showModes && comparing && p.availableModes.filter(value => modes.includes(value)).length > 1) || showScope,
      playback: showPlayback,
      sides: sidesOf(props),
      actions: [
        ...(showVaried ? (['varied'] as const) : []),
        ...(showZoom ? (['zoom'] as const) : []),
        ...(on('info') ? (['info'] as const) : []),
        ...(showFullscreen ? (['fullscreen'] as const) : []),
        ...(on('search') ? (['filter'] as const) : []),
      ],
    },
    `${comparing}-${mode}-${view}-${views.join(',')}-${showPlayback}-${showZoom}-${p.controls.length}-${p.stepEnds.length > 0}-${Boolean(props.actions)}-${p.availableModes.join(',')}-${p.variation?.within ?? 0}-${p.variation?.regenerated ?? 0}-${showScope && p.scope}`,
  )
  const centred = plan.cluster === 'centre'
  const filterFits = () => Boolean(row.current && filterFitsRow(row.current, {centred, sliderMin}))
  const inMore = (action: ToolbarAction) => plan.more.includes(action)
  const hasMore = plan.more.length > 0 || (showPlayback && plan.playback === 'minimal')
  const start = typeof props.toolbarStart === 'function' ? props.toolbarStart(plan.pair !== 'full', plan.pair) : props.toolbarStart
  const hasStart = Boolean(start)
  // Table and text are escape hatches: chosen under Settings' "Show as", and marked in the row by a chip that returns to the renderer.
  const showAs: ShowAsOptions = {view, views, onViewChange: setView, rendererTitle: renderer?.title}
  const chip = (
    <ShowAsChip
      view={view}
      rendererTitle={renderer?.title}
      onDismiss={renderer && views.includes('renderer') ? () => setView('renderer') : undefined}
    />
  )
  const settings = hasSettings(p, features, showAs) && <SettingsMenu projection={p} features={features} showAs={showAs} />
  const info = on('info') && <InfoButton projection={p} comparator={props.comparator} diagnostics={props.diagnostics} />
  const fullscreenState = useViewFullscreen(root)
  // The filter's open state outlives the toolbar's re-plans, which move the Filter block.
  const [filterOpen, setFilterOpen] = useState(false)
  const fullscreen = showFullscreen && <FullscreenButton target={root} fullscreen={fullscreenState} />
  const playback = showPlayback && (
    <div data-toolbar-region="playback" data-fit="row" className="ph-toolbar-playback pj:flex pj:min-w-0 pj:flex-1">
      <Playback
        projection={p}
        beforeLabel={beforeLabel}
        afterLabel={afterLabel}
        always={view !== 'renderer'}
        compact={plan.playback === 'compact'}
        minimal={plan.playback === 'minimal'}
        sliderMin={sliderMin}
        sliderFitMin={sliderFitMin}
        className="pj:flex-1"
      />
    </div>
  )
  const modeBlock = (showModes || showScope) && (
    <div
      data-toolbar-region="mode"
      className={cn(
        'ph-toolbar-mode pj:flex pj:shrink-0 pj:items-center pj:gap-1.5 pj:empty:hidden',
        // Centred, it keeps 24px (with the row's 6px gap) from the regions beside it, and the plan changes first.
        centred && 'pj:justify-self-center pj:px-[18px]',
      )}
    >
      {showModes && <ModeSwitch projection={p} modes={modes} form={plan.mode} />}
      {/* A row short enough to fold the mode into a menu leaves the scope to Settings' "Show". */}
      {showScope && plan.mode !== 'menu' && <ScopeSwitch projection={p} />}
    </div>
  )
  const endBlock = (
    <div data-toolbar-region="end" className="ph-toolbar-end pj:flex pj:shrink-0 pj:items-center pj:gap-1.5 pj:justify-self-end">
      {showVaried && !inMore('varied') && (
        <>
          <RegeneratedToggle projection={p} />
          <VariedToggle projection={p} />
        </>
      )}
      {chip}
      {showZoom && !inMore('zoom') && <ZoomControls projection={p} />}
      <div className="pj:flex pj:items-center pj:gap-0.5">
        {on('search') && !inMore('filter') && (
          <FilterButton projection={p} open={filterOpen} onOpenChange={setFilterOpen} canExpand={filterFits} />
        )}
        {settings}
        {!inMore('info') && info}
        {Boolean(props.actions) && <div className="ph-actions pj:flex pj:items-center pj:gap-1">{props.actions}</div>}
        {!inMore('fullscreen') && fullscreen}
        {hasMore && (
          <ToolbarMore
            projection={p}
            view={view}
            playback={showPlayback && plan.playback === 'minimal'}
            varied={showVaried && inMore('varied')}
            zoom={showZoom && inMore('zoom')}
            filter={on('search') && inMore('filter')}
            info={inMore('info') && info}
            fullscreen={inMore('fullscreen') && fullscreen}
          />
        )}
      </div>
    </div>
  )
  if (props.utilityArea) return <SidesToolbar toolbar={row} space={space} start={start} mode={modeBlock} end={endBlock} />
  return (
    <Toolbar ref={row} rows onKeyDown={space} className={cn(plan.rows === 2 && 'ph-toolbar-two-rows')}>
      {/* The mode region is centred on the row while the row has room for it there, else it follows the start region. */}
      <ToolbarRow centred={centred}>
        {hasStart ? (
          <div data-toolbar-region="start" className="ph-toolbar-start pj:flex pj:min-w-0 pj:shrink-0 pj:justify-self-start">
            {start}
          </div>
        ) : (
          // Nothing at the start: an empty first cell, measured as nothing (it stretches across its half).
          centred && <span aria-hidden="true" data-fit-min="0" />
        )}
        {modeBlock}
        {!centred && <span aria-hidden="true" data-fit-min="0" className="pj:flex-1" />}
        {endBlock}
      </ToolbarRow>
      {/* Ending in the slider (`minimal`), the row insets it so its thumb clears the border; a percent or button ends it at the edge inset. */}
      {showPlayback && plan.rows === 2 && (
        <ToolbarRow className={cn('ph-toolbar-playback-row', plan.playback === 'minimal' && 'pj:pr-1.5')}>{playback}</ToolbarRow>
      )}
    </Toolbar>
  )
}
