import { hashKey, type QueryClient, type QueryKey } from '@tanstack/react-query'
import { Schema } from 'effect'

import {
  type AutomationSnapshot,
  type CanvasDetail,
  type CoordinatorSnapshot,
  WorkspaceId,
  type Place,
  type ThreadSnapshot,
  touches,
  touchesAny,
  type WatchEvent,
} from '@althar/contracts'

import { heardRename } from './agentRenames'
import type { Client } from './client'
import { keys } from './reads'
import type { Synced } from './synced'

/*
 * What the window reads beside its store, kept current with the workspace. The store (data/synced.ts) keeps what a board,
 * Home and a thread show, and catches it up itself; the feed hears the same changes as the store does, as it hears
 * them, and what happens now on its own lane (`watchLive`), and ends the other reads a change touches, by the
 * contract's one rule of what a change touches (`touches`), so the cache never shows what the runtime has moved past:
 *
 * - a whole read (the projects, what the loop did on Home, a project's repositories, rules, notes, automations,
 *   canvases) is read again while it shows, gathered a moment so a burst of changes reads once; off screen it is only
 *   marked, and read again as the person next goes to it, behind what the window holds of it, which shows at once
 *   (`held`). What changes rarely and shows in other windows too (the connections, the skills) is read again on screen
 *   or not;
 * - plan usage, which the runtime sends whole whenever it changes, is put in the cache as it comes;
 * - a thread's head (a task's, or a project's coordinator) is only marked out of date. The screen showing it reads its
 *   head again as it hears the same change; its items are the store's. One that isn't showing is read again when it is
 *   next opened; one its project was renamed under, or its rules changed, at once where it shows;
 * - a log the workspace can't go on with from where the window stood in it (a project's, or the workspace's own) is read again on
 *   its own, the others going on: what its changes move, a project's screens and its threads' heads whole, as if each had
 *   changed (`restartReads`).
 *
 * A read the feed starts for what shows goes at once; one that also reads what doesn't show goes behind
 * (`client.behind`), where nobody waits on it, so the runtime answers a press first. In the lane, a screen's own read
 * waited behind every other the window had, and under agents' work showed seconds late (the responsiveness run's
 * `window.board`).
 *
 * A read that was under way when a change touched it may not hold it, so it is read once more as it ends, while it
 * shows; marked, where it doesn't. It is let finish, never cut short to begin again: changes that keep coming would
 * never let a slow read land, and the screen would show the one before them for as long as they came. Screens hear every
 * change through `listen`, from the moment they listen, and nothing in between is missed: what they show was read after
 * the last change that touched it.
 */

/** How long changes are gathered before what they touched is read again. */
export const GATHER = 60

/** How many threads and projects the feed remembers the last word of before it starts again (`missed`): more than a window holds. */
export const SAID_KEPT = 10_000

export interface Feed {
  /** Calls `listener` with every change from now on, until the returned function is called. */
  readonly listen: (listener: (event: WatchEvent) => void) => () => void
  /**
   * Calls `listener` each time the watch of what happens now starts listening, as it does again after it broke, and as
   * the workspace refuses the logs' watch whole, until the returned function is called: what streams only to those
   * listening, such as a command's output, may have been missed.
   */
  readonly rewatched: (listener: () => void) => () => void
  /** How many reads it remembers changes and beginnings for: only those the cache still holds. */
  readonly remembered: () => number
  /** Where the feed stands: what `missed` is asked from, by a screen that stops listening now. */
  readonly now: () => number
  /**
   * Whether anything was said since `since` (from `now`) of a thread, or of its project as each of its threads holds it:
   * what a screen that stopped listening then may have missed. Anything, where the watch broke or the workspace refused it
   * whole meanwhile, or of a project whose log was read again, as what came between is unknown.
   */
  readonly missed: (since: number, of: { readonly threadId: string; readonly projectId: string }) => boolean
  readonly stop: () => void
}

/** A whole read a change ends, and whether it is read again off screen too. */
interface Due {
  readonly key: QueryKey
  readonly offScreen: boolean
}

/** Every read the cache holds by a name, of a project where one is said: each shown, read again while it shows. */
const named = (cache: QueryClient, name: string, projectId: string | null = null): ReadonlyArray<Due> =>
  cache
    .getQueryCache()
    .findAll({ queryKey: projectId === null ? [name] : [name, projectId] })
    .map((query) => ({ key: query.queryKey, offScreen: false }))

/** The whole reads a place a change touched shows: a board, Home's cards and a thread's items are the store's. */
const placeReads = (cache: QueryClient, place: Place): ReadonlyArray<Due> => {
  switch (place.place) {
    case 'projects':
      return [{ key: keys.projects, offScreen: false }]
    // What the loop did, and when the person last looked: its cards and calls are the store's.
    case 'home':
      return [{ key: keys.home, offScreen: false }]
    // The connections and the skills, as a window changes them: so every other window shows them too.
    case 'connections':
      return [{ key: keys.connections, offScreen: true }]
    case 'skills':
      return [{ key: keys.skills, offScreen: true }]
    case 'agentTools':
      return named(cache, 'agentTools')
    case 'repositories':
      return place.projectId === null ? named(cache, 'repositories') : [{ key: keys.repositories(place.projectId), offScreen: false }]
    case 'tracker':
      return place.projectId === null ? named(cache, 'projectTracker') : [{ key: keys.projectTracker(place.projectId), offScreen: false }]
    case 'rules':
      return place.projectId === null ? named(cache, 'rules') : [{ key: keys.rules(place.projectId), offScreen: false }]
    case 'notes':
      return [{ key: keys.notes(place.projectId), offScreen: false }]
    case 'automations':
      return [{ key: keys.automations(place.projectId), offScreen: false }]
    // An automation's page; for a run, every one of its project's, as a run names its occurrence.
    case 'automation':
      return place.automationId !== null
        ? [{ key: keys.automation(place.automationId), offScreen: false }]
        : cache
            .getQueryCache()
            .findAll({ queryKey: ['automation'] })
            .filter((query) => (query.state.data as AutomationSnapshot | undefined)?.automation.projectId === place.projectId)
            .map((query) => ({ key: query.queryKey, offScreen: false }))
    case 'canvases':
      return [{ key: keys.canvases(place.projectId), offScreen: false }]
    case 'canvas':
      return [{ key: keys.canvas(place.canvasId), offScreen: false }]
    // What a project's chats are drawing, and the place a first save makes for its artifacts.
    case 'artifacts':
      return [
        { key: keys.artifactsDrawing(place.projectId), offScreen: false },
        { key: keys.artifactsPlace(place.projectId), offScreen: false },
      ]
    case 'settings':
      return [{ key: keys.settings, offScreen: false }]
    case 'settingChanges':
      return named(cache, 'settingChanges')
    case 'instructions':
      return named(cache, 'instructions')
    case 'agents':
      return [
        { key: keys.agentCatalog, offScreen: false },
        { key: keys.status, offScreen: true },
      ]
    // Finished tasks' folders, which go and come back with their worktrees and with tasks settling (ADR-056).
    case 'folders':
      return [{ key: keys.folders, offScreen: false }]
    // Its merged work by day, only while its settings show it.
    case 'pulse':
      return [{ key: keys.pulse(place.projectId), offScreen: false }]
    // A board's cards are the store's; a thread's head is the screen's to read again (`threadReads`); the pickers, the
    // presets and the devices are read where they show.
    case 'board':
    case 'coordinator':
    case 'thread':
    case 'threads':
    case 'models':
    case 'presets':
    case 'devices':
      return []
  }
}

/** The whole reads a change ends. The projects, the home and the rest only while they show: off screen, each is read as it next opens. */
const wholeReads = (cache: QueryClient, places: ReadonlyArray<Place>): ReadonlyArray<Due> =>
  places.flatMap((place) => placeReads(cache, place))

/**
 * The threads' heads in the cache a change moves, and whether each is read again where it shows: its own and a
 * coordinator's it moves, only marked, as the screen showing it reads its head itself; every one of a project whose name
 * or rules moved, which each says, at once.
 */
const threadReads = (cache: QueryClient, places: ReadonlyArray<Place>): ReadonlyArray<{ readonly key: QueryKey; readonly now: boolean }> =>
  places.flatMap((place) => {
    switch (place.place) {
      case 'thread':
        return [
          { key: keys.thread(place.threadId), now: false },
          ...cache
            .getQueryCache()
            .findAll({ queryKey: ['coordinator'] })
            .filter((query) => (query.state.data as CoordinatorSnapshot | undefined)?.threadId === place.threadId)
            .map((query) => ({ key: query.queryKey, now: false })),
        ]
      case 'coordinator':
        return named(cache, 'coordinator', place.projectId).map(({ key }) => ({ key, now: false }))
      case 'threads':
        return [
          ...cache
            .getQueryCache()
            .findAll({ queryKey: ['thread'] })
            .filter((query) => (query.state.data as ThreadSnapshot | undefined)?.project.id === place.projectId)
            .map((query) => ({ key: query.queryKey, now: true })),
          ...named(cache, 'coordinator', place.projectId).map(({ key }) => ({ key, now: false })),
        ]
      default:
        return []
    }
  })

/** The reads of no project a change on the workspace's own log moves, and those of every project a connection does. */
const WORKSPACE_LOG = new Set([
  'home',
  'projects',
  'connections',
  'settings',
  'skills',
  'status',
  'agentCatalog',
  'folders',
  'repositories',
  'projectTracker',
])

/** The reads of a project or (null) of none: on the workspace's log, those of none. */
const EITHER = new Set(['settingChanges', 'instructions', 'agentTools', 'search'])

/**
 * The reads a log the window is to read again may have moved (`SnapshotRequired`), and none of the other logs'. A
 * project's: its own, by their keys and by what they hold (its threads, automations and canvases), with the home and
 * the projects, which show its cards. The workspace's own: what changes of no project move, the home, the projects, the
 * connections and where each project's code and tracker are, the settings, the skills and the agents. What the store
 * holds of it, the store reads again itself.
 */
const restartReads = (cache: QueryClient, log: string): ReadonlyArray<QueryKey> => {
  const workspaceLog = Schema.is(WorkspaceId)(log)
  return cache
    .getQueryCache()
    .getAll()
    .filter(({ queryKey: [name, of], state }) => {
      if (workspaceLog) return WORKSPACE_LOG.has(String(name)) || (EITHER.has(String(name)) && of === null)
      if (name === 'home' || name === 'projects' || of === log) return true
      if (name === 'thread') return (state.data as ThreadSnapshot | undefined)?.project.id === log
      if (name === 'automation') return (state.data as AutomationSnapshot | undefined)?.automation.projectId === log
      return name === 'canvas' && (state.data as CanvasDetail | undefined)?.summary.projectId === log
    })
    .map((query) => query.queryKey)
}

const isThread = (key: QueryKey) => key[0] === 'thread' || key[0] === 'coordinator'

/**
 * Follows what the store hears of the workspace's logs, and what happens now, keeping `cache` up to date, until `stop`: from
 * where the store stands, so nothing after what it holds is missed.
 */
export const follow = (
  client: Pick<Client, 'watchLive' | 'behind'>,
  cache: QueryClient,
  synced: Pick<Synced, 'heard' | 'refused'>,
): Feed => {
  const listeners = new Set<(event: WatchEvent) => void>()
  const rewatching = new Set<() => void>()
  // Changes heard so far; for each read, by its key's hash, how many had been heard when a change last touched it, and when it last began.
  let heardSoFar = 0
  const touched = new Map<string, number>()
  const begun = new Map<string, number>()
  const due = new Map<string, Due>()
  let timer: ReturnType<typeof setTimeout> | undefined

  const readDue = () => {
    timer = undefined
    const reads = [...due.values()]
    due.clear()
    // A read under way is let finish, not cut short and begun again: changes that keep coming would never let a slow one
    // land. It is read once more as it ends, for what came while it ran.
    // What shows is read at once: in the lane behind, each waited for the rest of the window's, and a board under agents'
    // work showed seconds late. Only what also reads off screen goes behind, as nobody waits on that.
    for (const { key, offScreen } of reads) {
      const read = () =>
        void cache.invalidateQueries({ queryKey: key, exact: true, refetchType: offScreen ? 'all' : 'active' }, { cancelRefetch: false })
      if (offScreen) client.behind(read)
      else read()
    }
  }

  /** Which reads a change touched are read again off screen too, by their keys' hashes: a read under way is read once more there as well. */
  const readsOffScreen = new Map<string, boolean>()

  /*
   * What a screen that stopped listening may have missed (`missed`): how many things the feed had said by the last it said
   * of each thread, anything on it, and of each project, what each of its threads holds of it: its name, its rules, what
   * Althar runs of it, or its log read again. A screen kept hidden hears nothing, and shown again reads itself again only
   * where something of its own came meanwhile. Forgotten whole, past a size no window reaches, as the watch breaks, where
   * what streams only to those listening may have gone by, and as the workspace refuses it whole: every screen shown again
   * then reads itself again.
   */
  let said = 0
  let forgotten = 0
  const lastSaid = new Map<string, number>()
  const forget = () => {
    said += 1
    forgotten = said
    lastSaid.clear()
  }
  const saying = (event: WatchEvent) => {
    said += 1
    if (lastSaid.size >= SAID_KEPT) forget()
    if ('threadId' in event && event.threadId !== null) lastSaid.set(`thread:${event.threadId}`, said)
    if (event._tag === 'Launches' || (event._tag === 'Changed' && event.projectId !== null && touchesAny(event, 'threads')))
      lastSaid.set(`project:${event.projectId}`, said)
    // A project's log read again: anything of it may have been missed.
    if (event._tag === 'SnapshotRequired') lastSaid.set(`project:${event.log}`, said)
  }

  // A read under way when a change touched it is read once more; one begun after the change holds it. A read the cache let go is forgotten.
  const unsubscribe = cache.getQueryCache().subscribe((event) => {
    if (event.type === 'removed') {
      touched.delete(event.query.queryHash)
      begun.delete(event.query.queryHash)
      readsOffScreen.delete(event.query.queryHash)
      return
    }
    if (event.type !== 'updated') return
    const { queryHash, queryKey } = event.query
    if (event.action.type === 'fetch') return void begun.set(queryHash, heardSoFar)
    if (event.action.type !== 'success' || event.action.manual === true) return
    const last = touched.get(queryHash)
    const began = begun.get(queryHash)
    if (last === undefined || began === undefined || last <= began) return
    begun.set(queryHash, heardSoFar)
    // Read now, so not again when the gathered changes are read.
    due.delete(queryHash)
    const refetchType = !isThread(queryKey) && readsOffScreen.get(queryHash) === true ? 'all' : 'active'
    const read = () => void cache.invalidateQueries({ queryKey, exact: true, refetchType }, { cancelRefetch: false })
    if (refetchType === 'all') client.behind(read)
    else read()
  })

  const heard = (event: WatchEvent) => {
    saying(event)
    const places = event._tag === 'Changed' ? touches(event) : []
    if (event._tag === 'Changed' || event._tag === 'Launches') {
      heardSoFar += 1
      // A run starting or ending changes whether a finished task's folder can be cleaned up.
      const reads = event._tag === 'Changed' ? wholeReads(cache, places) : [{ key: keys.folders, offScreen: false }]
      for (const read of reads) {
        const hash = hashKey(read.key)
        // Only a read the cache holds can be under way, and needs its change remembered.
        if (cache.getQueryCache().get(hash) !== undefined) {
          touched.set(hash, heardSoFar)
          readsOffScreen.set(hash, read.offScreen || (readsOffScreen.get(hash) ?? false))
        }
        // Off screen if any change gathered with it says so.
        due.set(hash, { key: read.key, offScreen: read.offScreen || (due.get(hash)?.offScreen ?? false) })
      }
      if (due.size > 0) timer ??= setTimeout(readDue, GATHER)
    }
    // A log to read again, the others going on: what it moves is read again whole, at once where it shows, threads too, and
    // as it next opens where it doesn't; one under way, once more as it lands.
    if (event._tag === 'SnapshotRequired') {
      heardSoFar += 1
      for (const queryKey of restartReads(cache, event.log)) {
        touched.set(hashKey(queryKey), heardSoFar)
        void cache.invalidateQueries({ queryKey, exact: true, refetchType: 'active' }, { cancelRefetch: false })
      }
    }
    if (event._tag === 'Changed') {
      if (event.renamedTo !== undefined) heardRename(event.aggregateId, event.renamedTo, event.renamedByAgent === true)
      // A thread on screen reads its own head as it hears its changes, its items being the store's; one whose project's
      // name or rules moved, which it says, is read again at once where it shows.
      for (const { key: queryKey, now } of threadReads(cache, places)) {
        if (cache.getQueryState(queryKey) === undefined) continue
        touched.set(hashKey(queryKey), heardSoFar)
        void cache.invalidateQueries({ queryKey, exact: true, refetchType: now ? 'active' : 'none' })
      }
    }
    // Plan usage comes whole each time, so it is the cache's as it is, not read again.
    if (event._tag === 'PlanUsage') cache.setQueryData(keys.planUsage, event.usage)
    // The Althar account changed: the person's own window reads it again; nothing of it comes on the feed.
    if (event._tag === 'CloudAccount') {
      void cache.invalidateQueries({ queryKey: keys.cloudAccount, exact: true })
      void cache.invalidateQueries({ queryKey: keys.cloudSignInWays, exact: true })
      void cache.invalidateQueries({ queryKey: keys.cloudPlaces, exact: true })
    }
    for (const listener of listeners) listener(event)
  }

  let watched = false
  // What happens now, apart from the logs: a watch that broke may have missed a plan usage, which only it says changed,
  // and what streams only to those listening.
  const unwatchLive = client.watchLive(heard, () => {
    if (watched) {
      forget()
      void cache.invalidateQueries({ queryKey: keys.planUsage, exact: true })
      void cache.invalidateQueries({ queryKey: keys.folders, exact: true })
      void cache.invalidateQueries({ queryKey: keys.cloudAccount, exact: true })
    }
    watched = true
    for (const listener of rewatching) listener()
  })
  // The logs, as the store hears them, from where it stands.
  const unhear = synced.heard(heard)
  const unrefused = synced.refused(() => {
    // The workspace refused the watch whole, and the store goes on from a fresh read: every old read goes. Cancel in-flight
    // reads before resetting so none can land afterwards.
    void cache.cancelQueries().then(() => cache.resetQueries())
    touched.clear()
    begun.clear()
    due.clear()
    forget()
    for (const listener of rewatching) listener()
  })
  return {
    listen: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    rewatched: (listener) => {
      rewatching.add(listener)
      return () => void rewatching.delete(listener)
    },
    remembered: () => new Set([...touched.keys(), ...begun.keys()]).size,
    now: () => said,
    missed: (since, { threadId, projectId }) =>
      since < forgotten || (lastSaid.get(`thread:${threadId}`) ?? 0) > since || (lastSaid.get(`project:${projectId}`) ?? 0) > since,
    stop: () => {
      unwatchLive()
      unhear()
      unrefused()
      unsubscribe()
      clearTimeout(timer)
      listeners.clear()
      rewatching.clear()
    },
  }
}
