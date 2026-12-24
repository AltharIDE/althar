import { type QueryClient, useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { type AppPreferences, DEFAULT_PREFERENCES, type PreferenceKey } from '../../../main/preferences/appPreferences'
import { useServices } from '../../data/Services'

/*
 * The app's own preferences (main/appPreferences), as Settings changes them
 * and the window uses them, such as the editor files open in. One read for
 * the window, kept until a change. A change shows at once, and a read
 * still on its way is dropped so it can't put back what was there before.
 * Changes are ordered across the window, wherever they were made: only the
 * latest one's answer is shown. Any change the main process can't keep is
 * said by `failed`, and what it kept is read again. One made in another
 * window shows here as main keeps it, but while one of this window's is on
 * its way: that one's answer has both.
 */

const KEY = ['preferences'] as const

/* Changes made in a window, by its cache, in the order they were made. */
const made = new WeakMap<QueryClient, number>()
/* How many of them main hasn't answered yet. */
const asked = new WeakMap<QueryClient, number>()
const asking = (cache: QueryClient, by: 1 | -1) => asked.set(cache, (asked.get(cache) ?? 0) + by)

export interface PreferencesModel {
  /** As kept, or where each starts until the main process says. */
  readonly preferences: AppPreferences
  /** Whether the main process has said yet. */
  readonly read: boolean
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: <K extends PreferenceKey>(key: K, value: AppPreferences[K]) => void
}

export const usePreferences = (): PreferencesModel => {
  const { host, cache } = useServices()
  const read = useQuery({ queryKey: KEY, queryFn: () => host.preferences(), staleTime: Number.POSITIVE_INFINITY })
  const [failed, setFailed] = useState(false)
  useEffect(
    () =>
      host.onPreferences((now) => {
        const free = () => (asked.get(cache) ?? 0) === 0
        // As a change made here: a read on its way is older than this.
        if (free()) void cache.cancelQueries({ queryKey: KEY }).then(() => void (free() && cache.setQueryData(KEY, now)))
      }),
    [host, cache],
  )

  const set = <K extends PreferenceKey>(key: K, value: AppPreferences[K]) => {
    const at = (made.get(cache) ?? 0) + 1
    made.set(cache, at)
    const latest = () => made.get(cache) === at
    setFailed(false)
    asking(cache, 1)
    // A read on its way is dropped first, as its answer would be older than this.
    void cache.cancelQueries({ queryKey: KEY }).then(() => {
      cache.setQueryData<AppPreferences>(KEY, (now) => ({ ...(now ?? DEFAULT_PREFERENCES), [key]: value }))
      host.setPreference(key, value).then(
        (kept) => {
          asking(cache, -1)
          if (latest()) cache.setQueryData(KEY, kept)
        },
        () => {
          asking(cache, -1)
          setFailed(true)
          void cache.invalidateQueries({ queryKey: KEY })
        },
      )
    })
  }

  return { preferences: read.data ?? DEFAULT_PREFERENCES, read: read.data !== undefined, failed, set }
}
