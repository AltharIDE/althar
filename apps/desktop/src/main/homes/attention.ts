import { type AttentionEvent, emitterPort } from '@althar/contracts'

import { watchRuntimeAttention } from '../runtimeProcess/runtimeAttention'
import type { HomePort } from './pictures'

/*
 * What a home says needs the person, heard on this computer as its own
 * runtime's is: a notification of each kind they want told, and how many
 * things wait there on the Dock, the taskbar or the launcher. A home's
 * window drew what waited, but only main hears this computer's runtime, so a
 * task on a home that needed the person said so nowhere outside its window.
 * One connection a home, of its own, opened as a connected window of it
 * would open one (as its pictures are), while a window on it is open; it
 * closes with the home's last window. One that drops takes the home's count
 * with it, and is opened again when a window on the home next connects.
 */

export interface HomeAttentionEvents {
  /** What the home said, as its runtime said it. */
  readonly heard: (homeId: string, event: AttentionEvent) => void
  /** The home isn't heard any more: what it said waits is no longer known. */
  readonly gone: (homeId: string) => void
  readonly failed: (homeId: string, reason: string) => void
}

interface Watching {
  readonly controller: AbortController
  stop?: () => void
}

export const homeAttention = (port: HomePort, events: HomeAttentionEvents) => {
  const watching = new Map<string, Watching>()

  const end = (homeId: string, which: Watching) => {
    if (watching.get(homeId) !== which) return
    watching.delete(homeId)
    which.controller.abort()
    which.stop?.()
    events.gone(homeId)
  }

  return {
    /** Hears the home, unless it is heard already: as a window on it connects. */
    watch: (homeId: string) => {
      if (watching.has(homeId)) return
      const one: Watching = { controller: new AbortController() }
      watching.set(homeId, one)
      port(homeId, one.controller.signal).then(
        (opened) => {
          if (watching.get(homeId) !== one) return opened.close()
          one.stop = watchRuntimeAttention(
            emitterPort(opened),
            (event) => {
              if (watching.get(homeId) === one) events.heard(homeId, event)
            },
            (reason) => {
              if (watching.get(homeId) !== one) return
              end(homeId, one)
              events.failed(homeId, reason)
            },
          )
        },
        (error: unknown) => {
          if (watching.get(homeId) !== one) return
          end(homeId, one)
          events.failed(homeId, error instanceof Error ? error.message : String(error))
        },
      )
    },
    /** Stops hearing the home, as its last window closes. */
    forget: (homeId: string) => {
      const one = watching.get(homeId)
      if (one !== undefined) end(homeId, one)
    },
    stop: () => {
      for (const [homeId, one] of watching) end(homeId, one)
    },
  }
}
