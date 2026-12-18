import { useEffect, useEffectEvent, useSyncExternalStore } from 'react'

/*
 * A project's coordinator asked for, words having been put in its composer,
 * or words said to it from elsewhere (the workspace's ask, a chat made a task):
 * its view goes to its conversation, the coordinator's own over any aside,
 * even where the address already asks for that conversation and so changes
 * nothing, and says the words there as its own composer would, so they show
 * at once and the coordinator starts for them where it isn't running. Kept
 * until that project's view takes it, a cold load included.
 *
 * Words said so are answered once the view has sent them: whether the
 * coordinator took them. Or, where no view of the project took them, they
 * are given back unsaid and never go later: asked for again first, the
 * project's screen left or its conversation not read before it took them,
 * or no screen of it shown in time to.
 */

/** What became of words said to a coordinator: taken, refused by it, or given back unsaid, no view of its project having taken them. */
export type Said = 'taken' | 'refused' | 'unclaimed'

interface Wanted {
  readonly projectId: string
  readonly words: string | null
  /** Told what became of the words; null where there are none. */
  readonly answer: ((said: Said) => void) | null
}

/** How long words wait for a screen of their project to be shown at all, before they are given back. */
export const UNSHOWN = 10_000

let wanted: Wanted | null = null
const listeners = new Set<() => void>()
const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}
const current = () => wanted
const changed = () => listeners.forEach((one) => one())

/** The projects whose screen is shown now, each by how many say so. */
const showing = new Map<string, number>()
const shown = (projectId: string) => (showing.get(projectId) ?? 0) > 0

/** Words still waiting for `projectId`'s view are given back unsaid, and the ask goes. */
const withdraw = (projectId: string) => {
  const ask = wanted
  if (ask === null || ask.answer === null || ask.projectId !== projectId) return
  wanted = null
  changed()
  ask.answer('unclaimed')
}

/** Asks a project's view for its coordinator's conversation. */
export const openCoordinator = (projectId: string) => {
  wanted?.answer?.('unclaimed')
  wanted = { projectId, words: null, answer: null }
  changed()
}

/** Asks a project's view for its coordinator's conversation, and to say `words` to it there: what became of them. */
export const sayToCoordinator = (projectId: string, words: string): Promise<Said> =>
  new Promise((answer) => {
    wanted?.answer?.('unclaimed')
    const ask: Wanted = { projectId, words, answer }
    wanted = ask
    changed()
    // Its screen not shown yet, it has a while to be: a project that never opens, its address failing, doesn't keep them.
    if (!shown(projectId))
      setTimeout(() => {
        if (wanted === ask && !shown(projectId)) withdraw(projectId)
      }, UNSHOWN)
  })

/**
 * A project's view takes the ask for its coordinator, once: with the words to say to it, or null where there are none. Where
 * it says them, it gives back whether the coordinator took them.
 */
export const useCoordinatorWanted = (projectId: string | null, show: (words: string | null) => Promise<boolean> | void) => {
  const asked = useSyncExternalStore(subscribe, current)
  const open = useEffectEvent(show)
  useEffect(() => {
    if (asked === null || projectId === null || asked.projectId !== projectId) return
    wanted = null
    changed()
    const said = open(asked.words)
    const answer = asked.answer
    if (answer !== null)
      void Promise.resolve(said ?? false).then(
        (taken) => answer(taken ? 'taken' : 'refused'),
        () => answer('refused'),
      )
  }, [asked, projectId])
}

/**
 * A project's screen, while it is shown (a kept screen hidden runs no effects): words said to its coordinator it can't take,
 * its conversation not read (`failed`), or once it is left before it took them, are given back unsaid.
 */
export const useCoordinatorShown = (projectId: string, failed: boolean) => {
  useEffect(() => {
    if (failed) {
      withdraw(projectId)
      return
    }
    showing.set(projectId, (showing.get(projectId) ?? 0) + 1)
    return () => {
      const left = (showing.get(projectId) ?? 1) - 1
      if (left === 0) showing.delete(projectId)
      else showing.set(projectId, left)
      // Shown again at once (the same screen's effects run again, or another of it takes its place), they still wait for it.
      setTimeout(() => {
        if (!shown(projectId)) withdraw(projectId)
      }, 0)
    }
  }, [projectId, failed])
}
