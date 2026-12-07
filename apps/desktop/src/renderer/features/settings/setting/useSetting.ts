import { useQuery } from '@tanstack/react-query'
import { useCallback, useState } from 'react'

import type { AppSettings } from '@althar/contracts'

import { usePress } from '../../../data/press'
import { keys, reads } from '../../../data/reads'
import { useServices } from '../../../data/Services'

/*
 * Althar's settings, as Settings shows and changes them, one setting a hook
 * (`useCoAuthor`, `useReviewSeal`…). A change shows at once (data/press.ts);
 * if the runtime can't keep it, and it is still the latest of that hook's,
 * the view reads again what the runtime kept, and says so.
 */

export interface Setting {
  /** Undefined until they are read. */
  readonly settings: AppSettings | undefined
  /** The last change couldn't be kept. */
  readonly failed: boolean
  /** Shows the settings as `next` has them, and keeps it by `send`; `kept` follows once the runtime has it. */
  readonly change: (next: (was: AppSettings) => AppSettings, send: () => Promise<void>, kept?: () => void) => void
}

export const useSetting = (): Setting => {
  const { client, cache } = useServices()
  const settings = useQuery(reads(client).settings()).data
  const [failed, setFailed] = useState(false)
  // Changes in the order they were made: only the latest failing reads again.
  const press = usePress({ latest: true })

  const change = useCallback(
    (next: (was: AppSettings) => AppSettings, send: () => Promise<void>, kept?: () => void) =>
      void press({
        show: () => {
          cache.setQueryData<AppSettings>(keys.settings, (was) => (was === undefined ? was : next(was)))
          setFailed(false)
        },
        send,
        kept,
        back: () => {
          // Not the opposite of what was asked: what the runtime kept, as it says.
          void cache.refetchQueries({ queryKey: keys.settings })
          setFailed(true)
        },
      }),
    [cache, press],
  )

  return { settings, failed, change }
}
