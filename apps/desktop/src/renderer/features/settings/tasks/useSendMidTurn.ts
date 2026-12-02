import { useCallback } from 'react'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * What sending does while an agent is mid-turn, as Settings shows and changes it: queue the message for the turn's end,
 * its default, or steer the agent with it at once. A change shows at once; one the runtime can't keep reads again what it kept.
 */

export type SendMidTurn = 'queue' | 'steer'

export interface SendMidTurnModel {
  readonly to: SendMidTurn
  readonly failed: boolean
  readonly set: (to: SendMidTurn) => void
}

/** Null until the settings are read. */
export const useSendMidTurn = (): SendMidTurnModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (to: SendMidTurn) =>
      change(
        (was) => ({ ...was, sendMidTurn: to }),
        () => client.setSendMidTurn({ to }),
      ),
    [change, client],
  )

  return settings === undefined ? null : { to: settings.sendMidTurn ?? 'queue', failed, set }
}
