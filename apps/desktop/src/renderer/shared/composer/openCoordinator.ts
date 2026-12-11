import { useEffect, useEffectEvent, useSyncExternalStore } from 'react'

/*
 * A project's coordinator asked for, words having been put in its composer,
 * or words said to it from elsewhere (the home's ask, a chat made a task):
 * its view goes to its conversation, the coordinator's own over any aside,
 * even where the address already asks for that conversation and so changes
 * nothing, and says the words there as its own composer would, so they show
 * at once and the coordinator starts for them where it isn't running. Kept
 * until that project's view takes it, a cold load included.
 */

let wanted: { readonly projectId: string; readonly words: string | null } | null = null
const listeners = new Set<() => void>()
const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}
const current = () => wanted

/** Asks a project's view for its coordinator's conversation. */
export const openCoordinator = (projectId: string) => {
  wanted = { projectId, words: null }
  listeners.forEach((one) => one())
}

/** Asks a project's view for its coordinator's conversation, and to say `words` to it there. */
export const sayToCoordinator = (projectId: string, words: string) => {
  wanted = { projectId, words }
  listeners.forEach((one) => one())
}

/** A project's view takes the ask for its coordinator, once: with the words to say to it, or null where there are none. */
export const useCoordinatorWanted = (projectId: string | null, show: (words: string | null) => void) => {
  const asked = useSyncExternalStore(subscribe, current)
  const open = useEffectEvent(show)
  useEffect(() => {
    if (asked === null || projectId === null || asked.projectId !== projectId) return
    wanted = null
    listeners.forEach((one) => one())
    open(asked.words)
  }, [asked, projectId])
}
