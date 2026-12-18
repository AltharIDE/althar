import type { AnyRouter } from '@tanstack/react-router'
import { useEffect, useSyncExternalStore } from 'react'

import { Room } from '@althar/ui/foundations'

import type { Client } from '../../data/client'
import { useServices } from '../../data/Services'
import { tabsStoreOf } from '../tabs/store'

/*
 * Where each task was opened from, so back goes there: the workspace (its Needs
 * you), or a project (its conversation, board, Needs you, artifacts,
 * automations, or the window's search from there), on the view it was on
 * then, and the automation open where that was Automations, however long
 * ago and whatever the project's screen has done or forgotten since.
 * A task opened from another task goes back where that one would; one
 * opened from anywhere else (a notification over the settings, a link
 * kept from before) goes back to its own project. A project's tab that
 * opens on its task is a switch of tab, not an opening: the task keeps
 * where it was first opened from.
 */

/** A project's own place: the view it was on, and the automation open in Automations, as they were when the task opened. */
export interface ProjectPlace {
  readonly room?: Room
  readonly automation?: string
}

export type Origin = { readonly kind: 'home' } | ({ readonly kind: 'project'; readonly projectId: string } & ProjectPlace)

interface OriginStore {
  readonly subscribe: (listener: () => void) => () => void
  readonly of: (threadId: string) => Origin | null
  /** The window goes to a place, from another; from a project, where in it it was. */
  readonly went: (from: string | null, to: string, place?: ProjectPlace) => void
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
    went: (from, to, place = {}) => {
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
            ? { kind: 'project', projectId: decodeURIComponent(fromProject), ...place }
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
  const { client } = useServices()
  const store = originStoreOf(client)
  const tabs = tabsStoreOf(client)
  useEffect(
    () =>
      router.subscribe('onBeforeNavigate', ({ fromLocation, toLocation, pathChanged }) => {
        if (!pathChanged) return
        const from = fromLocation?.pathname ?? null
        const projectId = from === null ? undefined : PROJECT.exec(from)?.[1]
        if (projectId === undefined) return store.went(from, toLocation.pathname)
        // The view it is on, as the project keeps it; the automation open, as its address keeps it, for Automations alone.
        const { kept, pending } = tabs.get()
        const id = decodeURIComponent(projectId)
        const room = kept?.rooms?.[id] ?? pending[id]
        const automation = (fromLocation?.search as { automation?: unknown } | undefined)?.automation
        store.went(from, toLocation.pathname, {
          ...(room === undefined ? {} : { room }),
          ...(room === Room.Automations && typeof automation === 'string' && automation !== '' ? { automation } : {}),
        })
      }),
    [router, store, tabs],
  )
}

/** Where this task was opened from, if the window knows. */
export const useOrigin = (threadId: string): Origin | null => {
  const store = originStoreOf(useServices().client)
  return useSyncExternalStore(store.subscribe, () => store.of(threadId))
}
