import { useCallback } from 'react'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * Whether every automation is paused, as Settings shows and changes it: none
 * starts until the person turns it off; runs under way finish. A change
 * shows at once, here and on every project's Automations; if the runtime
 * can't keep it, and it is still the latest, what it kept is read again, and
 * the view says so.
 */

export interface AutomationsPausedModel {
  readonly on: boolean
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (on: boolean) => void
}

/** Null until the settings are read. */
export const useAutomationsPaused = (): AutomationsPausedModel | null => {
  const { client, cache } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (on: boolean) =>
      change(
        (was) => ({ ...was, automationsPaused: on }),
        () => client.setAutomationsPaused({ paused: on }),
        // Every project's automations say whether they are all paused.
        () => void cache.invalidateQueries({ queryKey: ['automations'] }),
      ),
    [cache, change, client],
  )

  return settings === undefined ? null : { on: settings.automationsPaused, failed, set }
}
