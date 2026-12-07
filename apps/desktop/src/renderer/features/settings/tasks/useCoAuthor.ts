import { useCallback } from 'react'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * Whether Althar is co-author of the commits and pull requests it sends, as
 * Settings shows and changes it. A change shows at once; if the runtime
 * can't keep it, and it is still the latest, the view reads again what the
 * runtime kept, and says so.
 */

export interface CoAuthorModel {
  readonly on: boolean
  /** The trailer each commit gets while it is on. */
  readonly line: string
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (on: boolean) => void
}

/** Null until the settings are read. */
export const useCoAuthor = (): CoAuthorModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (on: boolean) =>
      change(
        (was) => ({ ...was, coAuthor: { ...was.coAuthor, on } }),
        () => client.setCoAuthor({ on }),
      ),
    [change, client],
  )

  return settings === undefined ? null : { on: settings.coAuthor.on, line: settings.coAuthor.line, failed, set }
}
