import { useCallback } from 'react'

import { useServices } from '../../../data/Services'
import { canCall } from '../../../data/client'
import { useSetting } from '../setting/useSetting'

/*
 * What "Run it" on a pull request from outside the team does without asking
 * (a task is a conversation plus parts, "Running someone else's pull
 * request"): ask each time, its default, run safely, or trust it fully. It
 * only answers the question: the code runs once the person says Run it. A
 * change shows at once; one the runtime can't keep reads again what it kept.
 */

export type RunOutside = 'ask' | 'safe' | 'full'

export interface RunOutsideModel {
  readonly to: RunOutside
  readonly failed: boolean
  readonly set: (to: RunOutside) => void
}

/** Null until the settings are read. */
export const useRunOutside = (): RunOutsideModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (to: RunOutside) =>
      change(
        (was) => ({ ...was, runOutside: to }),
        () => client.setRunOutside({ to }),
      ),
    [change, client],
  )

  // Trusting outside code is the person's own word: a workspace on another computer keeps it from its window, which shows none.
  return settings === undefined || !canCall(client, 'SetRunOutside') ? null : { to: settings.runOutside ?? 'ask', failed, set }
}
