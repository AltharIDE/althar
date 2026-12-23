import { Effect, Stream } from 'effect'

import type { Follows } from './follow'

/*
 * A window of the desktop app, as the responsiveness run has one: it follows
 * the runtime's change feed over its own connection and reads again what the
 * app's window would (follow.ts, from feed.ts, useTask.ts, useProject.ts and
 * useEdge.ts), timing each read; and it makes the calls the run asks of it,
 * as the person's presses do. It runs on a thread of its own (windowWorker.ts),
 * as a window runs in a process of its own, so what it decodes is never the
 * runtime's thread's work.
 */

/** The whole reads a window may show: the projects (its sidebar), the workspace, its project's board. */
export type Shown = 'projects' | 'home' | 'board'

export interface WindowSetup {
  readonly name: string
  /** A window of the app, or the edge (the notch, or the menu bar's sheet), which reads only the workspace. */
  readonly kind: 'window' | 'edge'
  readonly projectId: string
  /** The task whose screen is open, by its thread: read item by item as it changes. */
  readonly thread?: string
  /** The project's screen is open: its coordinator's thread, read item by item as it changes, its cards too. */
  readonly coordinator?: boolean
  /** The whole reads on screen; the others are held, read again off screen only where the feed does (`offScreen`). */
  readonly shows?: ReadonlyArray<Shown>
  /** The edge is seen, not the menu bar's sheet kept hidden between clicks. */
  readonly seen?: boolean
  readonly follows: Follows
}

/** What a window's connection offers, as this commit's API and contracts have it. */
export interface Features {
  /** `GetThreadItems`, several items in one call. */
  readonly items: boolean
  /** The lane header a read nobody waits on carries. */
  readonly lane: boolean
}

/** What the run asks of a window, and what it answers. */
export type Asked =
  | { readonly op: 'call'; readonly id: number; readonly method: string; readonly payload?: unknown; readonly want?: boolean }
  | { readonly op: 'burst'; readonly id: number; readonly method: string; readonly payloads: ReadonlyArray<unknown> }
  | { readonly op: 'stats'; readonly id: number; readonly reset: boolean }
  /** Hear the feed and count it, but read nothing again for it, as a window no one looks at; or read again. */
  | { readonly op: 'still'; readonly id: number; readonly still: boolean }
  | { readonly op: 'stop'; readonly id: number }

export interface Answer {
  readonly id: number
  readonly ms?: number
  readonly each?: ReadonlyArray<number>
  readonly ok?: boolean
  readonly error?: string
  /** The call doesn't exist on this commit's API. */
  readonly missing?: boolean
  readonly value?: unknown
  readonly stats?: WindowStats
  /** Said as the window starts. */
  readonly features?: Features
}

export interface WindowStats {
  readonly name: string
  /** How long it has watched since it was last reset, in ms. */
  readonly ms: number
  /** Each read it made of its own, following the feed, by what it read: how long each took, in ms. */
  readonly reads: Readonly<Record<string, ReadonlyArray<number>>>
  /** How many items its screens read of what changed, by screen, whether one call an item or several in one. */
  readonly items: Readonly<Record<string, number>>
  /** The whole reads a change only marked, off screen or hidden, to be read as they next show. */
  readonly marked: Readonly<Record<string, number>>
  readonly failed: Readonly<Record<string, number>>
  /** What its watch delivered, by event: how many, and their size as JSON. */
  readonly watched: Readonly<Record<string, { readonly n: number; readonly bytes: number }>>
  /** The changes it heard, by what changed. */
  readonly changed: Readonly<Record<string, number>>
  /** The connection broke, and why. */
  readonly broke: string | null
  /** Each change it heard: its cursor, and when, in ms since the epoch (`Date.now`, one clock for every thread). */
  readonly heard: ReadonlyArray<readonly [number, number]>
  /**
   * What its screens showed of the changes they heard, by what read it: the first change the read was for, by its
   * cursor, and when the read had answered, in ms since the epoch.
   */
  readonly shown: Readonly<Record<string, ReadonlyArray<readonly [number, number]>>>
  /** What its own reads were answered with, by what it read, as JSON, in bytes. */
  readonly readBytes: Readonly<Record<string, number>>
}

type Call = (payload?: unknown) => unknown
type Client = Readonly<Record<string, Call | undefined>>

interface Item {
  readonly id: string
  readonly kind: string
  readonly input?: { readonly state?: string } | null
  readonly content?: { readonly taskId?: string }
}

/** What still waits its turn among the items a screen holds (renderer shared/items/items.ts `waiting`). */
const waiting = (items: ReadonlyMap<string, Item>) =>
  [...items.values()].flatMap((item) => (item.kind === 'user_message' && item.input?.state === 'queued' ? [item.id] : []))

/**
 * Runs a window: `behind` marks a call as one nobody waits on, as client.ts's `behind` does (the lane header), where
 * this commit has the lane; `most` is how many items one `GetThreadItems` reads.
 */
export const runWindow = (
  client: Client,
  setup: WindowSetup,
  post: (answer: Answer) => void,
  behind: ((call: Effect.Effect<unknown, unknown>) => Effect.Effect<unknown, unknown>) | undefined,
  most: number,
) => {
  const { follows } = setup
  const shows = new Set(setup.shows ?? [])
  const batched = follows.batched && client.GetThreadItems !== undefined
  let began = performance.now()
  let reads = new Map<string, Array<number>>()
  let items = new Map<string, number>()
  let marked = new Map<string, number>()
  let failed = new Map<string, number>()
  let watched = new Map<string, { n: number; bytes: number }>()
  let changed = new Map<string, number>()
  let broke: string | null = null
  let heardAt: Array<readonly [number, number]> = []
  let shown = new Map<string, Array<readonly [number, number]>>()
  let readBytes = new Map<string, number>()
  const add = (map: Map<string, number>, key: string, by = 1) => map.set(key, (map.get(key) ?? 0) + by)
  /** At most so many of each, between two reads of its stats, so a long run holds a sample of them rather than all. */
  const MOST = 50_000
  /** The newest change heard, and that as its stats were last reset: a read for a change before then is no sample of these. */
  let latest = -1
  let floor = -1
  let still = false
  /** A read that showed the changes from `since` on, answered `at`. */
  const showed = (what: string, since: number | undefined, at = Date.now()) => {
    if (since === undefined || since <= floor) return
    const list = shown.get(what) ?? []
    if (list.length < MOST) list.push([since, at])
    shown.set(what, list)
  }

  const call = async (method: string, payload?: unknown, aside = false): Promise<unknown> => {
    const made = client[method]?.(payload) as Effect.Effect<unknown, unknown> | undefined
    if (made === undefined) throw new Error(`no call ${method}`)
    return Effect.runPromise(aside && behind !== undefined ? behind(made) : made)
  }
  /**
   * A read the window makes of its own, timed under `what`: behind, where the feed started it and reads go behind. `since`,
   * the first change it reads for, by its cursor, where a change started it.
   */
  const timed = async (what: string, method: string, payload?: unknown, aside = false, since?: number) => {
    const start = performance.now()
    try {
      const answer = await call(method, payload, aside)
      const at = Date.now()
      add(readBytes, what, Buffer.byteLength(JSON.stringify(answer ?? null)))
      showed(what, since, at)
      return answer
    } catch {
      add(failed, what)
      return undefined
    } finally {
      const list = reads.get(what) ?? []
      list.push(performance.now() - start)
      reads.set(what, list)
    }
  }

  /* The whole reads (feed.ts `wholeReads`): one at a time each, read once more as it ends where a change came meanwhile. */
  const whole = new Map<string, { running: boolean; again: boolean }>()
  /** The first change each whole read is due for, by its cursor, until the read starts. */
  const dueSince = new Map<string, number>()
  const readWhole = (key: string, what: string, method: string, payload?: unknown): void => {
    const state = whole.get(key) ?? { running: false, again: false }
    whole.set(key, state)
    if (state.running && follows.oneAtATime) return void (state.again = true)
    state.running = true
    const since = dueSince.get(key)
    dueSince.delete(key)
    void timed(what, method, payload, follows.behind, since).finally(() => {
      state.running = false
      if (state.again) {
        state.again = false
        readWhole(key, what, method, payload)
      }
    })
  }
  const gathered = new Map<string, () => void>()
  let gathering: ReturnType<typeof setTimeout> | undefined
  const gather = (key: string, read: () => void, ms: number) => {
    gathered.set(key, read)
    gathering ??= setTimeout(() => {
      gathering = undefined
      const now = [...gathered.values()]
      gathered.clear()
      for (const one of now) one()
    }, ms)
  }
  /** A whole read due for a change, by its cursor, gathered with the others. */
  const due = (key: string, cursor: number, read: () => void) => {
    if (!dueSince.has(key)) dueSince.set(key, cursor)
    gather(key, read, follows.gather)
  }
  /** A whole read a change touched, by its cursor: read again where it shows, or off screen where the feed reads those too; else marked. */
  const touched = (key: Shown | 'connections', read: () => void, cursor: number, offScreen = follows.offScreen) => {
    if (key === 'connections' || shows.has(key) || offScreen) due(key, cursor, read)
    else add(marked, key)
  }

  /* A thread on screen (useTask.ts, useProject.ts): what changed, item by item or in one call, and its head where anything else did. */
  const screen = (what: 'thread' | 'coordinator') => {
    const held = new Map<string, Item>()
    // A coordinator's thread is named by its first read.
    let threadId = what === 'thread' ? (setup.thread ?? '') : ''
    /** What changed since it last read, and the first change of it, by its cursor. */
    let changes = {
      head: false,
      cards: false,
      automations: false,
      items: new Set<string>(),
      tasks: new Set<string>(),
      since: undefined as number | undefined,
    }
    let timer: ReturnType<typeof setTimeout> | undefined
    const keep = (value: unknown) => {
      const page = value as { readonly threadId?: string; readonly items?: ReadonlyArray<Item> } | undefined
      if (page?.threadId !== undefined) threadId = page.threadId
      for (const item of page?.items ?? []) held.set(item.id, item)
    }
    const readItems = (ids: Iterable<string>) => {
      const asked = [...new Set(ids)]
      if (asked.length === 0) return Promise.resolve()
      add(items, what, asked.length)
      if (!batched)
        return Promise.all(
          asked.map((itemId) =>
            timed(`${what}.item`, 'GetThreadItem', { threadId, itemId }).then((item) =>
              item === null ? void held.delete(itemId) : item === undefined ? undefined : void held.set(itemId, item as Item),
            ),
          ),
        )
      // client.ts `getThreadItems`: as many calls as it takes, each of at most `most`, and what none found is gone.
      return Promise.all(
        Array.from({ length: Math.ceil(asked.length / most) }, (_, at) =>
          timed(`${what}.items`, 'GetThreadItems', { threadId, itemIds: asked.slice(at * most, (at + 1) * most) }),
        ),
      ).then((read) => {
        const found = new Map(
          (read.flat() as ReadonlyArray<Item | undefined>).flatMap((item) => (item === undefined ? [] : [[item.id, item]])),
        )
        for (const id of asked) {
          const item = found.get(id)
          if (item === undefined) held.delete(id)
          else held.set(id, item)
        }
      })
    }
    const readHead = (also: Iterable<string>) =>
      timed(
        `${what}.head`,
        what === 'thread' ? 'GetThread' : 'GetCoordinator',
        what === 'thread' ? { threadId, limit: 0 } : { projectId: setup.projectId, limit: 0 },
      ).finally(() => readItems(new Set([...also, ...waiting(held)])))
    const readChanged = () => {
      timer = undefined
      const now = changes
      changes = { head: false, cards: false, automations: false, items: new Set(), tasks: new Set(), since: undefined }
      const read = new Set(now.items)
      // Every task card it holds, as the app does; or, where its source no longer says so, those of the tasks that changed.
      for (const item of held.values())
        if (now.cards && item.kind === 'task' && (follows.everyCard || now.tasks.has(item.content?.taskId ?? ''))) read.add(item.id)
      if (now.automations) for (const item of held.values()) if (item.kind === 'automation') read.add(item.id)
      void (now.head ? readHead(read) : readItems(read)).then(() => showed(`${what}.screen`, now.since))
    }
    const open = async () =>
      keep(
        await timed(
          `${what}.open`,
          what === 'thread' ? 'GetThread' : 'GetCoordinator',
          what === 'thread' ? { threadId } : { projectId: setup.projectId },
        ),
      )
    const heard = (event: Changed) => {
      if (what === 'coordinator' && event.threadId === threadId && event.aggregateType === 'thread') {
        readWhole('coordinator', 'coordinator.whole', 'GetCoordinator', { projectId: setup.projectId })
        return
      }
      const ofItsRules = what === 'thread' && event.aggregateType === 'policy' && event.projectId === setup.projectId
      if (event.threadId === threadId || ofItsRules) {
        if (event.aggregateType === 'thread_item') changes.items.add(event.aggregateId)
        else changes.head = true
        if (event.aggregateType === 'user_input') for (const id of waiting(held)) changes.items.add(id)
      } else if (what === 'thread') return
      else if (event.aggregateType === 'connection') changes.head = true
      else if (event.projectId === setup.projectId && follows.cards.includes(event.aggregateType)) {
        changes.cards = true
        if (event.aggregateType === 'card' || event.aggregateType === 'task') changes.tasks.add(event.aggregateId)
      } else if (event.projectId === setup.projectId && follows.automations.includes(event.aggregateType)) changes.automations = true
      else return
      changes.since ??= event.cursor
      timer ??= setTimeout(readChanged, follows.threadGather)
    }
    return { open, heard }
  }
  const screens = [
    ...(setup.thread === undefined ? [] : [screen('thread')]),
    ...(setup.coordinator === true ? [screen('coordinator')] : []),
  ]

  let edgeTimer: ReturnType<typeof setTimeout> | undefined
  let edgeSince: number | undefined
  const heard = (event: WatchEvent) => {
    const tag = event._tag
    const was = watched.get(tag) ?? { n: 0, bytes: 0 }
    was.n += 1
    was.bytes += Buffer.byteLength(JSON.stringify(event))
    watched.set(tag, was)
    if (tag !== 'Changed') return
    const change = event as Changed
    const type = change.aggregateType
    add(changed, type)
    if (heardAt.length < MOST) heardAt.push([change.cursor, Date.now()])
    latest = Math.max(latest, change.cursor)
    if (still) return
    if (setup.kind === 'edge') {
      // The edge's own read of the workspace (useEdge.ts `followEdge`): a burst once, never a permission the rules answered;
      // hidden, only marked, where the app's edge reads only while it is seen.
      if (!follows.home.includes(type) || follows.homeShown.includes(type)) return
      edgeSince ??= change.cursor
      edgeTimer ??= setTimeout(() => {
        edgeTimer = undefined
        const since = edgeSince
        edgeSince = undefined
        if (follows.edgeSeen && setup.seen === false) add(marked, 'edge.home')
        else void timed('edge.home', 'GetHome', {}, follows.behind, since)
      }, follows.edgeGather)
      return
    }
    // The window's whole reads: what shows, and, where the feed reads them off screen, what it holds.
    const at = change.cursor
    if (follows.projects.includes(type)) touched('projects', () => readWhole('projects', 'projects', 'ListProjects'), at)
    if (follows.home.includes(type))
      touched('home', () => readWhole('home', 'home', 'GetHome', {}), at, follows.offScreen && !follows.homeShown.includes(type))
    if (change.projectId === setup.projectId && follows.board.includes(type))
      touched('board', () => readWhole('board', 'board', 'GetBoard', { projectId: setup.projectId }), at)
    if (follows.connections.includes(type)) touched('connections', () => readWhole('connections', 'connections', 'ListConnections'), at)
    // What only a project's screen shows (reads.ts `projectReads`), read again while it shows.
    if (setup.coordinator === true && change.projectId === setup.projectId) {
      if (follows.rules.includes(type))
        due('rules', at, () => readWhole('rules', 'rules', 'GetProjectRules', { projectId: setup.projectId }))
      if (follows.automations.includes(type))
        due('automations', at, () => readWhole('automations', 'automations', 'GetAutomations', { projectId: setup.projectId }))
    }
    for (const one of screens) one.heard(change)
  }

  const watch = client.Watch?.(follows.deltas ? { deltas: true } : {}) as Stream.Stream<WatchEvent, unknown> | undefined
  if (watch !== undefined)
    Effect.runFork(
      Stream.runForEach(watch, (event) => Effect.sync(() => heard(event))).pipe(
        Effect.catchCause((cause) => Effect.sync(() => void (broke = String(cause).slice(0, 400)))),
      ),
    )
  // What it shows as it opens, read once: the projects, the home, its project's board, and the screen that is open.
  if (setup.kind === 'edge') void timed('edge.home', 'GetHome', {})
  else {
    void timed('projects', 'ListProjects')
    void timed('home', 'GetHome', {})
    void timed('board', 'GetBoard', { projectId: setup.projectId })
    void timed('connections', 'ListConnections')
    if (setup.coordinator === true) {
      void timed('rules', 'GetProjectRules', { projectId: setup.projectId })
      void timed('automations', 'GetAutomations', { projectId: setup.projectId })
    }
    for (const one of screens) void one.open()
  }

  const stats = (reset: boolean): WindowStats => {
    const made: WindowStats = {
      name: setup.name,
      ms: performance.now() - began,
      reads: Object.fromEntries(reads),
      items: Object.fromEntries(items),
      marked: Object.fromEntries(marked),
      failed: Object.fromEntries(failed),
      watched: Object.fromEntries(watched),
      changed: Object.fromEntries(changed),
      broke,
      heard: heardAt,
      shown: Object.fromEntries(shown),
      readBytes: Object.fromEntries(readBytes),
    }
    if (reset) {
      began = performance.now()
      floor = latest
      reads = new Map()
      items = new Map()
      marked = new Map()
      failed = new Map()
      watched = new Map()
      changed = new Map()
      heardAt = []
      shown = new Map()
      readBytes = new Map()
    }
    return made
  }

  /** What the run asks: a press's call, a burst of calls at once, what it has counted, or to stop. */
  return async (asked: Asked) => {
    if (asked.op === 'stats') return post({ id: asked.id, stats: stats(asked.reset) })
    if (asked.op === 'stop') return post({ id: asked.id, ok: true })
    if (asked.op === 'still') {
      still = asked.still
      return post({ id: asked.id, ok: true })
    }
    if (client[asked.method] === undefined) return post({ id: asked.id, missing: true, ok: false })
    if (asked.op === 'burst') {
      const start = performance.now()
      const each = await Promise.all(
        asked.payloads.map(async (payload) => {
          const one = performance.now()
          await call(asked.method, payload).catch(() => undefined)
          return performance.now() - one
        }),
      )
      return post({ id: asked.id, ms: performance.now() - start, each, ok: true })
    }
    const start = performance.now()
    try {
      const value = await call(asked.method, asked.payload)
      const ms = performance.now() - start
      // Copied as JSON: what decoding made may not cross to the run's thread as it is.
      return post({ id: asked.id, ms, ok: true, ...(asked.want === true ? { value: JSON.parse(JSON.stringify(value ?? null)) } : {}) })
    } catch (error) {
      return post({ id: asked.id, ms: performance.now() - start, ok: false, error: String(error).slice(0, 400) })
    }
  }
}

interface Changed {
  readonly _tag: 'Changed'
  readonly cursor: number
  readonly aggregateType: string
  readonly aggregateId: string
  readonly projectId: string | null
  readonly threadId: string | null
}

type WatchEvent = { readonly _tag: string } & Partial<Changed>
