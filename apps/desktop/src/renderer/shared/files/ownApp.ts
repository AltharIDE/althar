import { useMemo } from 'react'

import { useServices } from '../../data/Services'

/** How the runtime is asked for the app a file's kind has, rather than an editor (`runtime/editors.ts`). */
const OWN_APP = 'app'

/**
 * Opens a thread's file in the app its kind has on this computer: undefined where its files aren't here, in a window on
 * another computer's home or a task at work on a worker (`away`).
 */
export const useOwnApp = (threadId: string | null, away = false): ((path: string) => void) | undefined => {
  const { client } = useServices()
  return useMemo(
    () =>
      threadId === null || away || client.connection !== undefined
        ? undefined
        : (path) => void client.openCode({ threadId, editor: OWN_APP, path }).catch(() => false),
    [client, threadId, away],
  )
}
