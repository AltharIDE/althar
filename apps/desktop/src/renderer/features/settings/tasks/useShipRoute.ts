import { useCallback } from 'react'

import type { ShipRoute } from '@althar/contracts'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * The route the person's Ships take unless they choose another for one, as Ship's Make this my default sets it: absent until
 * they make one theirs. A change shows at once; one the runtime can't keep reads again what it kept.
 */

export interface ShipRouteModel {
  /** Their default, null where they haven't made one: each task's own then. */
  readonly route: ShipRoute | null
  readonly failed: boolean
  readonly set: (route: ShipRoute | null) => void
}

/** Null until the settings are read. */
export const useShipRoute = (): ShipRouteModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (route: ShipRoute | null) =>
      change(
        (was) => {
          const { shipRoute: _was, ...rest } = was
          return route === null ? rest : { ...rest, shipRoute: route }
        },
        () => client.setShipRoute({ route }),
      ),
    [change, client],
  )

  return settings === undefined ? null : { route: settings.shipRoute ?? null, failed, set }
}
