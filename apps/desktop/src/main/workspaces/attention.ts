import { type AttentionEvent, emitterPort } from '@althar/contracts'

import { watchRuntimeAttention } from '../runtimeProcess/runtimeAttention'
import type { WorkspacePort } from './pictures'

/*
 * What a workspace says needs the person, heard on this computer as its own
 * runtime's is: a notification of each kind they want told, and how many
 * things wait there on the Dock, the taskbar or the launcher. A workspace's
 * window drew what waited, but only main hears this computer's runtime, so a
 * task on a workspace that needed the person said so nowhere outside its window.
 * One connection a workspace, of its own, opened as a connected window of it
 * would open one (as its pictures are), while a window on it is open; it
 * closes with the workspace's last window. One that drops takes the workspace's count
 * with it, and is opened again when a window on the workspace next connects.
 */

export interface HomeAttentionEvents {
  /** What the workspace said, as its runtime said it. */
  readonly heard: (workspaceId: string, event: AttentionEvent) => void
  /** The workspace isn't heard any more: what it said waits is no longer known. */
  readonly gone: (workspaceId: string) => void
  readonly failed: (workspaceId: string, reason: string) => void
}

interface Watching {
  readonly controller: AbortController
  stop?: () => void
}

export const workspaceAttention = (port: WorkspacePort, events: HomeAttentionEvents) => {
  const watching = new Map<string, Watching>()

  const end = (workspaceId: string, which: Watching) => {
    if (watching.get(workspaceId) !== which) return
    watching.delete(workspaceId)
    which.controller.abort()
    which.stop?.()
    events.gone(workspaceId)
  }

  return {
    /** Hears the workspace, unless it is heard already: as a window on it connects. */
    watch: (workspaceId: string) => {
      if (watching.has(workspaceId)) return
      const one: Watching = { controller: new AbortController() }
      watching.set(workspaceId, one)
      port(workspaceId, one.controller.signal).then(
        (opened) => {
          if (watching.get(workspaceId) !== one) return opened.close()
          one.stop = watchRuntimeAttention(
            emitterPort(opened),
            (event) => {
              if (watching.get(workspaceId) === one) events.heard(workspaceId, event)
            },
            (reason) => {
              if (watching.get(workspaceId) !== one) return
              end(workspaceId, one)
              events.failed(workspaceId, reason)
            },
          )
        },
        (error: unknown) => {
          if (watching.get(workspaceId) !== one) return
          end(workspaceId, one)
          events.failed(workspaceId, error instanceof Error ? error.message : String(error))
        },
      )
    },
    /** Stops hearing the workspace, as its last window closes. */
    forget: (workspaceId: string) => {
      const one = watching.get(workspaceId)
      if (one !== undefined) end(workspaceId, one)
    },
    stop: () => {
      for (const [workspaceId, one] of watching) end(workspaceId, one)
    },
  }
}
