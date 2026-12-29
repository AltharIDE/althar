import { useEffect, useState } from 'react'

import { useServices } from '../../../data/Services'

/*
 * Whether the system refused to keep this computer awake when Althar last
 * asked (main/attention/awake.ts), as the main process says it changes: said
 * beside Keep awake, so the switch doesn't seem to hold what it can't. False
 * until the system refuses, and where the page can't say.
 */
export const useAwakeRefused = (): boolean => {
  const { host } = useServices()
  const [refused, setRefused] = useState(false)

  useEffect(() => {
    const awake = host.awake
    if (awake === undefined) return
    let heard = false
    let live = true
    const off = awake.onRefused((now) => {
      heard = true
      setRefused(now)
    })
    // As it is now, unless a change was heard first, which is newer.
    void awake.refused().then(
      (now) => {
        if (live && !heard) setRefused(now)
      },
      () => undefined,
    )
    return () => {
      live = false
      off()
    }
  }, [host])

  return refused
}
