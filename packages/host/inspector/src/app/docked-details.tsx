import {useSyncExternalStore, type ComponentProps} from 'react'
import {DetailPanel} from '@githubnext/projections-host/ui'
import type {DetailsDock} from '../details.js'

/** What the docked details read: the presented view's controller, and where evidence opens. */
export type DockedDetailsProps = Pick<ComponentProps<typeof DetailsDock>, 'store' | 'onOpen' | 'beforeLabel'>

/**
 * A bare view's selection details docked beside the whole view, its header level with the toolbar, or under the view
 * on a narrow frame (`detailsPanel`): the host's `DetailPanel` in place of the view's floating card. With nothing
 * selected it takes no room.
 */
export function DockedDetails({store, onOpen, beforeLabel}: DockedDetailsProps) {
  const projection = useSyncExternalStore(store.subscribe, store.get, store.get)
  if (!projection?.selectedRow) return null
  return (
    <DetailPanel
      projection={projection}
      onOpen={onOpen}
      beforeLabel={beforeLabel}
      className="pi-docked-details pj:max-h-[50%] pj:shrink-0 pj:border-t pj:border-divider pj:sm:max-h-none pj:sm:w-80 pj:sm:border-t-0 pj:sm:border-l"
    />
  )
}
