import { hashKey, type QueryClient, type QueryKey } from '@tanstack/react-query'
import { Schema } from 'effect'

import {
  type AutomationSnapshot,
  type CanvasDetail,
  type CoordinatorSnapshot,
  type FeedPositions,
  HomeId,
  type ThreadSnapshot,
  type WatchEvent,
} from '@althar/contracts'

import { heardRename } from './agentRenames'
import type { Client } from './client'
import { keys } from './reads'

/*
 * The window's one watch on the runtime's change feed. Every change it hears
 * ends the reads it touches, so the cache never shows what the runtime has
 * moved past:
 *
 * - a whole read (the projects, the home, a board) is read again while it
 *   shows, gathered a moment so a burst of changes reads once; off screen it
 *   is only marked, and read again as the person next goes to it, behind
 *   what the window holds of it, which shows at once (`held`). Every card an
 *   agent's edit moves would otherwise read every board the window ever
 *   opened, on the runtime's one thread. What changes rarely and shows in
 *   other windows too (the connections, the skills) is read again on screen
 *   or not;
 * - what moves a board, the home and the cards in a coordinator's thread is
 *   one change, `card`: the runtime works a task's card out again as
 *   anything of the task changes, whatever kind of record it is (its
 *   `TASK_OF`), and says `card` only where it came out different, its calls
 *   included, or where a read since gave out a card it never saw (a commit
 *   made by hand moves one with nothing recorded); and a project's own calls, its coordinator's questions, as a
 *   `card` of the project. So no change a card shows is missed, and what is said in a
 *   thread, most of what changes, reads one card there rather than a board
 *   here. A task's view hears the same `card` on its thread, and reads its
 *   head from the same card;
 * - plan usage, which the runtime sends whole whenever it changes, is put in
 *   the cache as it comes;
 * - a thread (a task's, or a project's coordinator) is only marked out of
 *   date. The screen showing it reads what changed item by item, as it hears
 *   the same change; one that isn't showing is read again when it is next
 *   opened;
 * - a log the home can't go on with from where the window stood in it (a
 *   project's, or the home's own) is read again on its own, the others going
 *   on: what its changes move, a project's screens and its threads whole, as
 *   if each had changed (`restartReads`).
 *
 * A read the feed starts for what shows goes at once; one that also reads
 * what doesn't show goes behind (`client.behind`), where nobody waits on it,
 * so the runtime answers a press first. In the lane, a screen's own read
 * waited behind every other the window had, and under agents' work showed
 * seconds late (the responsiveness run's `window.board`).
 *
 * A read that was under way when a change touched it may not hold it, so
 * it is read once more as it ends, while it shows; marked, where it doesn't. It is let finish, never cut short to
 * begin again: changes that keep coming would never let a slow read land,
 * and the screen would show the one before them for as long as they came.
 * Screens hear every change through `listen`, from
 * the moment they listen, and nothing in between is missed: what they show
 * was read after the last change that touched it.
 */

/** How long changes are gathered before what they touched is read again. */
export const GATHER = 60

/** How many threads and projects the feed remembers the last word of before it starts again (`missed`): more than a window holds. */
export const SAID_KEPT = 10_000

/**
 * What changes what a board shows: a task's card, which the runtime works
 * out again as anything of the task changes and says changed only where it
 * came out different, its calls included; the calls of no task, its
 * coordinator's questions, said as a card of the project; and the project itself.
 */
export const BOARD = new Set(['card', 'project'])

/** What changes the home: what changes a board, and a permission the rules answered. */
export const HOME = new Set([...BOARD, 'decision'])

/** What moves no more of the home than its count of permissions the rules answered, which comes with every edit an agent makes. */
export const HOME_SHOWN = new Set(['decision'])

/** What changes the projects as listed: a name, their tasks and runs, who is working, what waits on you. */
export const PROJECTS = new Set(['project', 'card', 'task', 'run', 'provider_session', 'attention_request'])

/** What changes a project's repositories as listed: the project itself, and its tasks, which count the ones they change; and, for every project, a connection. */
export const REPOSITORIES = new Set(['project', 'task'])

/** What changes the connections as listed: a connection, and a project, by whose repositories and name they say where its code is. */
export const CONNECTIONS = new Set(['connection', 'project'])

/** What changes the skills as listed: a skill installed, updated, rolled back, switched or removed, from any window. */
export const SKILLS = new Set(['skill'])

/**
 * The reads a setting an agent changed may end (ADR-097): who changed what, and the screens a project's settings are on;
 * and the person's instructions, which only they change, from another window.
 */
const SETTING_READS = new Set(['settingChanges', 'rules', 'repositories', 'projectTracker', 'instructions'])

/** Changes elsewhere in a project that move what a card in its coordinator's thread shows: a task's card, and what moves its head. */
export const CARDS = new Set(['card', 'provider_session', 'attention_request', 'task_plan', 'run', 'task', 'workspace'])

/**
 * What changes a project's automations: one of them, or one of its runs.
 * Each moves the Automations tab, the page of the automation it is of, and
 * the automation's cards in the coordinator's thread, which say where it stands.
 */
export const AUTOMATIONS = new Set(['automation', 'automation_occurrence', 'attention_request'])

export interface Feed {
  /** Calls `listener` with every change from now on, until the returned function is called. */
  readonly listen: (listener: (event: WatchEvent) => void) => () => void
  /**
   * Calls `listener` each time the watch starts listening, as it does again
   * after it broke, until the returned function is called: what streams only
   * to those listening, such as a command's output, may have been missed.
   */
  readonly rewatched: (listener: () => void) => () => void
  /** How many reads it remembers changes and beginnings for: only those the cache still holds. */
  readonly remembered: () => number
  /** Where the feed stands: what `missed` is asked from, by a screen that stops listening now. */
  readonly now: () => number
  /**
   * Whether anything was said since `since` (from `now`) of a thread, or of its project as each of its threads holds it:
   * what a screen that stopped listening then may have missed. Anything, where the watch broke or the home refused it
   * whole meanwhile, or of a project whose log was read again, as what came between is unknown.
   */
  readonly missed: (since: number, of: { readonly threadId: string; readonly projectId: string }) => boolean
  readonly stop: () => void
}

type Changed = Extract<WatchEvent, { _tag: 'Changed' }>

/** A whole read a change ends, and whether it is read again off screen too. */
interface Due {
  readonly key: QueryKey
  readonly offScreen: boolean
}

/** The whole reads a change ends. The projects, the home and a board only while they show: off screen, each is read as it next opens. */
const wholeReads = (cache: QueryClient, event: Changed): ReadonlyArray<Due> => [
  ...(PROJECTS.has(event.aggregateType) ? [{ key: keys.projects, offScreen: false }] : []),
  ...(HOME.has(event.aggregateType) ? [{ key: keys.home, offScreen: false }] : []),
  ...(event.projectId !== null && BOARD.has(event.aggregateType) ? [{ key: keys.board(event.projectId), offScreen: false }] : []),
  // The connections, which say where each project's code is: a connection, or a project's repositories, name or removal.
  ...(CONNECTIONS.has(event.aggregateType) ? [{ key: keys.connections, offScreen: true }] : []),
  // The skills each lead is given, as a window changes them: so every other window shows them too.
  ...(SKILLS.has(event.aggregateType) ? [{ key: keys.skills, offScreen: true }] : []),
  // Its repositories, and how many tasks under way change each, only while they show.
  ...(event.projectId !== null && REPOSITORIES.has(event.aggregateType)
    ? [{ key: keys.repositories(event.projectId), offScreen: false }]
    : []),
  // Every project's repositories that show, when a code host is connected or its sign-in stops working: where their work goes.
  ...(event.aggregateType === 'connection'
    ? cache
        .getQueryCache()
        .findAll({ queryKey: ['repositories'] })
        .map((query) => ({ key: query.queryKey, offScreen: false }))
    : []),
  // Its tracker (ADR-059), which follows a connection disconnected or made again, only while it shows.
  ...(event.projectId !== null && event.aggregateType === 'project'
    ? [{ key: keys.projectTracker(event.projectId), offScreen: false }]
    : []),
  ...(event.aggregateType === 'connection'
    ? cache
        .getQueryCache()
        .findAll({ queryKey: ['projectTracker'] })
        .map((query) => ({ key: query.queryKey, offScreen: false }))
    : []),
  // Its rules, which an answer can change too (Allow always, Deny always), only while they show.
  ...(event.projectId !== null && event.aggregateType === 'policy' ? [{ key: keys.rules(event.projectId), offScreen: false }] : []),
  // Its notes, which the coordinator keeps as the person decides, only while they show.
  ...(event.projectId !== null && event.aggregateType === 'project_note' ? [{ key: keys.notes(event.projectId), offScreen: false }] : []),
  // Its automations, and the page of the one that changed or ran, only while they show: what doesn't is read as it next opens.
  ...(event.projectId !== null && AUTOMATIONS.has(event.aggregateType)
    ? [{ key: keys.automations(event.projectId), offScreen: false }, ...automationReads(cache, event)]
    : []),
  // An agent's change to a setting (ADR-097): whichever screen shows it, and who changed what last, read again while they show.
  ...(event.aggregateType === 'setting'
    ? [
        { key: keys.settings, offScreen: false },
        { key: keys.skills, offScreen: false },
        ...cache
          .getQueryCache()
          .findAll({ predicate: (query) => SETTING_READS.has(String(query.queryKey[0])) })
          .map((query) => ({ key: query.queryKey, offScreen: false })),
      ]
    : []),
  ...(event.aggregateType === 'setting' && event.aggregateId.startsWith('acp-catalog:')
    ? [
        { key: keys.agentCatalog, offScreen: false },
        { key: keys.status, offScreen: true },
      ]
    : []),
  // The project's canvases and the one that changed (ADR-104): a version published, a comment sent or answered, one archived.
  ...(event.projectId !== null && event.aggregateType === 'canvas'
    ? [
        { key: keys.canvases(event.projectId), offScreen: false },
        { key: keys.canvas(event.aggregateId), offScreen: false },
        // A chat drawing a new artifact takes the first canvas it publishes.
        { key: keys.artifactsDrawing(event.projectId), offScreen: false },
        // A first save makes the project's place for artifacts.
        { key: keys.artifactsPlace(event.projectId), offScreen: false },
      ]
    : []),
  // An artifact's own chat starts or settles as a task does: one drawing a new artifact shows among the project's artifacts.
  ...(event.projectId !== null && event.aggregateType === 'task'
    ? [
        { key: keys.artifactsDrawing(event.projectId), offScreen: false },
        { key: keys.canvases(event.projectId), offScreen: false },
      ]
    : []),
  // Whether a drawing chat is at work follows its sessions and what it asks, not only the task.
  ...(event.projectId !== null && CARDS.has(event.aggregateType)
    ? [{ key: keys.artifactsDrawing(event.projectId), offScreen: false }]
    : []),
  // Finished tasks' folders, which go and come back with their worktrees and with tasks settling, only while they show (ADR-056).
  ...(event.aggregateType === 'workspace' || event.aggregateType === 'task' ? [{ key: keys.folders, offScreen: false }] : []),
]

/** The automations' pages a change moves: the one it is, or, for a run, every one of its project's, as a run names its occurrence. */
const automationReads = (cache: QueryClient, event: Changed): ReadonlyArray<Due> =>
  event.aggregateType === 'automation'
    ? [{ key: keys.automation(event.aggregateId), offScreen: false }]
    : cache
        .getQueryCache()
        .findAll({ queryKey: ['automation'] })
        .filter((query) => (query.state.data as AutomationSnapshot | undefined)?.automation.projectId === event.projectId)
        .map((query) => ({ key: query.queryKey, offScreen: false }))

/**
 * The threads in the cache a change moves: its own, a coordinator's whose
 * cards or head it changes, and every one of its project's when it is
 * renamed or its rules change, by whose switch a task allows everything.
 */
const threadReads = (cache: QueryClient, event: Changed): ReadonlyArray<QueryKey> => {
  const renamed =
    event.aggregateType === 'project' || event.aggregateType === 'policy'
      ? cache
          .getQueryCache()
          .findAll({ queryKey: ['thread'] })
          .filter((query) => (query.state.data as ThreadSnapshot | undefined)?.project.id === event.projectId)
          .map((query) => query.queryKey)
      : []
  const coordinators = cache
    .getQueryCache()
    .findAll({ queryKey: ['coordinator'] })
    .filter((query) => {
      const data = query.state.data as CoordinatorSnapshot | undefined
      return (
        data?.threadId === event.threadId ||
        event.aggregateType === 'connection' ||
        (event.projectId === query.queryKey[1] &&
          (CARDS.has(event.aggregateType) || AUTOMATIONS.has(event.aggregateType) || event.aggregateType === 'project'))
      )
    })
    .map((query) => query.queryKey)
  return [...(event.threadId === null ? [] : [keys.thread(event.threadId)]), ...coordinators, ...renamed]
}

/** The reads of no project a change on the home's own log moves, and those of every project a connection does. */
const HOME_LOG = new Set([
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

/** The reads of a project or (null) of none: on the home's log, those of none. */
const EITHER = new Set(['settingChanges', 'instructions', 'agentTools', 'search'])

/**
 * The reads a log the window is to read again may have moved (`SnapshotRequired`), and none of the other logs'. A
 * project's: its own, by their keys and by what they hold (its threads, automations and canvases), with the home and
 * the projects, which show its cards. The home's own: what changes of no project move, the home, the projects, the
 * connections and where each project's code and tracker are, the settings, the skills and the agents.
 */
const restartReads = (cache: QueryClient, log: string): ReadonlyArray<QueryKey> => {
  const home = Schema.is(HomeId)(log)
  return cache
    .getQueryCache()
    .getAll()
    .filter(({ queryKey: [name, of], state }) => {
      if (home) return HOME_LOG.has(String(name)) || (EITHER.has(String(name)) && of === null)
      if (name === 'home' || name === 'projects' || of === log) return true
      if (name === 'thread') return (state.data as ThreadSnapshot | undefined)?.project.id === log
      if (name === 'automation') return (state.data as AutomationSnapshot | undefined)?.automation.projectId === log
      return name === 'canvas' && (state.data as CanvasDetail | undefined)?.summary.projectId === log
    })
    .map((query) => query.queryKey)
}

const isThread = (key: QueryKey) => key[0] === 'thread' || key[0] === 'coordinator'

/**
 * Starts watching the runtime's changes after `from`, where a read said each of the home's logs stood (or from now),
 * keeping `cache` up to date, until `stop`.
 */
export const follow = (client: Client, cache: QueryClient, from?: FeedPositions): Feed => {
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
   * what streams only to those listening may have gone by, and as the home refuses it whole: every screen shown again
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
    if (
      event._tag === 'Launches' ||
      (event._tag === 'Changed' && event.projectId !== null && (event.aggregateType === 'project' || event.aggregateType === 'policy'))
    )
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
    if (event._tag === 'Changed' || event._tag === 'Launches') {
      heardSoFar += 1
      // A run starting or ending changes whether a finished task's folder can be cleaned up.
      const reads = event._tag === 'Changed' ? wholeReads(cache, event) : [{ key: keys.folders, offScreen: false }]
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
      // A thread on screen reads its own changes item by item, and its head as its project's rules change; a project's new name it reads again whole, at once.
      const renamed = event.aggregateType === 'project'
      for (const queryKey of threadReads(cache, event)) {
        if (cache.getQueryState(queryKey) === undefined) continue
        touched.set(hashKey(queryKey), heardSoFar)
        void cache.invalidateQueries({ queryKey, exact: true, refetchType: renamed ? 'active' : 'none' })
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
  const unwatch = client.watch(
    heard,
    from,
    () => {
      // A watch that broke may have missed a plan usage, which only the feed says changed: read again if it shows.
      if (watched) {
        forget()
        void cache.invalidateQueries({ queryKey: keys.planUsage, exact: true })
        void cache.invalidateQueries({ queryKey: keys.folders, exact: true })
        void cache.invalidateQueries({ queryKey: keys.cloudAccount, exact: true })
      }
      watched = true
      for (const listener of rewatching) listener()
    },
    () => {
      // The home refused the watch whole, and it goes on from a fresh read: every old read goes. Cancel in-flight reads
      // before resetting so none can land afterwards.
      void cache.cancelQueries().then(() => cache.resetQueries())
      touched.clear()
      begun.clear()
      due.clear()
      forget()
      for (const listener of rewatching) listener()
    },
  )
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
      unwatch()
      unsubscribe()
      clearTimeout(timer)
      listeners.clear()
      rewatching.clear()
    },
  }
}
