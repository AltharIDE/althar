import { useCallback, useState } from 'react'

import { useServices } from '../../data/Services'
import { hasOwnApp } from './shown'

/** How the runtime is asked for the app a file's kind has, rather than an editor (`runtime/editors.ts`). */
const OWN_APP = 'app'

export interface OwnApp {
  /** Opens a file of the thread's, by its whole path or as the thread names it; undefined for one with no app to open. */
  readonly opens: (path: string) => (() => void) | undefined
  /** Whether a file was the last asked for, and didn't open. */
  readonly unopened: (path: string) => boolean
}

/**
 * Opens a thread's files in the app each kind has on this computer: undefined where they aren't here, in a window on another
 * computer's workspace or a task at work on a worker (`away`).
 */
export const useOwnApp = (threadId: string | null, away = false): OwnApp | undefined => {
  const { client } = useServices()
  const [failed, setFailed] = useState<string | null>(null)
  const open = useCallback(
    async (thread: string, path: string) => {
      setFailed(null)
      const opened = await client.openCode({ threadId: thread, editor: OWN_APP, path }).catch(() => false)
      if (!opened) setFailed(path)
    },
    [client],
  )
  if (threadId === null || away || client.connection !== undefined) return undefined
  return {
    opens: (path) => (hasOwnApp(path) ? () => void open(threadId, path) : undefined),
    unopened: (path) => failed === path,
  }
}

/** What a viewer is given to open its file in its own app, and to say where it didn't. */
export const viewedIn = (app: OwnApp | undefined, path: string): { readonly onOpen?: () => void; readonly unopened?: boolean } => {
  const onOpen = app?.opens(path)
  return onOpen === undefined ? {} : { onOpen, unopened: app?.unopened(path) === true }
}
