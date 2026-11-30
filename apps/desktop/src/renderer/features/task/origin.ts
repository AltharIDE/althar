import type { AnyRouter } from '@tanstack/react-router'
import { useEffect, useSyncExternalStore } from 'react'

import type { Client } from '../../data/client'
import { useServices } from '../../data/services'

/*
 * Where each task was opened from, so back goes there: the home (its Needs
 * you), or a project (its conversation, board, Needs you, artifacts,
 * automations, or the window's search from there), on the view it was on.
 * A task opened from another task goes back where that one would; one
 * opened from anywhere else (a notification over the settings, a link
 * kept from before) goes back to its own project. A project's tab that
 * opens on its task is a switch of tab, not an opening: the task keeps
 * where it was first opened from.
 */

export type Origin = { readonly kind: 'home' } | { readonly kind: 'project'; readonly projectId: string }

interface OriginStore {
  readonly subscribe: (listener: () => void) => () => void
  readonly of: (threadId: string) => Origin | null
  /** The window goes to a place, from another. */
  readonly went: (from: string | null, to: string) => void
  /** A tab is about to open on this task, its place: it keeps its origin. */
  readonly byTab: (threadId: string) => void
}

const THREAD = /^\/threads\/([^/]+)\/?$/
const PROJECT = /^\/projects\/([^/]+)\/?$/

const make = (): OriginStore => {
  const origins = new Map<string, Origin>()
  const tabbed = new Set<string>()
  const listeners = new Set<() => void>()
  return {
    subscribe: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    of: (threadId) => origins.get(threadId) ?? null,
    went: (from, to) => {
      const threadId = THREAD.exec(to)?.[1]
      if (threadId === undefined) return
      if (tabbed.delete(threadId)) return
      const fromThread = from === null ? undefined : THREAD.exec(from)?.[1]
      const fromProject = from === null ? undefined : PROJECT.exec(from)?.[1]
      if (fromThread === threadId) return
      const origin: Origin | null =
        from === '/'
          ? { kind: 'home' }
          : fromProject !== undefined
            ? { kind: 'project', projectId: decodeURIComponent(fromProject) }
            : fromThread !== undefined
              ? (origins.get(fromThread) ?? null)
              : null
      if (origin === null) origins.delete(threadId)
      else origins.set(threadId, origin)
      listeners.forEach((listener) => listener())
    },
    byTab: (threadId) => void tabbed.add(threadId),
  }
}

const stores = new WeakMap<Client, OriginStore>()

/** One store a client, as the tabs' is: a test's window starts with none. */
export const originStoreOf = (client: Client): OriginStore => {
  const found = stores.get(client)
  if (found !== undefined) return found
  const made = make()
  stores.set(client, made)
  return made
}

/** Keeps, as the window goes from place to place, where each task was opened from. */
export const useOrigins = (router: AnyRouter) => {
  const store = originStoreOf(useServices().client)
  useEffect(
    () =>
      router.subscribe('onBeforeNavigate', ({ fromLocation, toLocation, pathChanged }) => {
        if (pathChanged) store.went(fromLocation?.pathname ?? null, toLocation.pathname)
      }),
    [router, store],
  )
}

/** Where this task was opened from, if the window knows. */
export const useOrigin = (threadId: string): Origin | null => {
  const store = originStoreOf(useServices().client)
  return useSyncExternalStore(store.subscribe, () => store.of(threadId))
}
