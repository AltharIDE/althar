import {
  ApiError,
  type CollectionAsk,
  type CollectionKey,
  COLLECTION_PAGE,
  type CollectionPlace,
  type CollectionRead,
  type CollectionsRead,
  comparePlaces,
  type FeedObject,
  type FeedPositions,
  type HeardEvent,
  type ObjectsWanted,
  placeIn,
} from '@althar/contracts'
import { Cause, Deferred, Effect, Exit, Queue, Stream } from 'effect'

import type { Projections } from '../store/store'
import type { Workspace } from '../sync/workspace'
import { boardTask, listedProject, message, taskCard } from './objects'

/*
 * A workspace of the store's tests: projects, their tasks' cards and threads' items, changed by the test, each change on its
 * project's log; a feed that sends what each change moved of what a watch asks, as the contract says, once the test
 * delivers it; and collections read as `GetCollections` reads them, from the same rule of where an object belongs
 * (`collectionsOf`). It is the contract's workspace in small, made to be read whole: `fresh` is what a read of all of a
 * collection gives now, which a test holds the store to. A thread or a project it has none of is not found, never
 * empty, as the runtime's.
 *
 * Its objects are in the workspace's shape (testing/objects.ts). A test may hold its reads back and let them go in another
 * order than they were asked (`pauseReads`, `resumeReads`), end its watches or refuse them whole, and restart a log.
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')
/** How many changes a thread catches up through before it is read anew, as the runtime's `CatchingUp`. */
const CATCHING_UP = 50

interface Task {
  readonly id: string
  readonly projectId: string
  readonly threadId: string
  title: string
  readonly createdAt: string
  settledAt: string | null
  gone: boolean
  /** Each title it had, from the change that gave it. */
  readonly titles: Array<{ readonly cursor: number; readonly title: string }>
}

interface Item {
  readonly id: string
  readonly threadId: string
  readonly sequence: number
  text: string
  withdrawn: boolean
  gone: boolean
}

interface Thread {
  readonly id: string
  readonly projectId: string
  version: number
  next: number
}

interface Project {
  readonly id: string
  name: string
  readonly coordinatorThreadId: string
}

interface Change {
  readonly cursor: number
  readonly log: string
  readonly sequence: number
  readonly checkpoint: string
  readonly aggregateType: string
  readonly aggregateId: string
  readonly projectId: string | null
  readonly threadId: string | null
  readonly command: string | undefined
  /** The objects it moved, by key. */
  readonly moves: ReadonlyArray<string>
  /** Whether the workspace can tell what it moved: where it can't, it sends none. */
  readonly unknown: boolean
}

interface Watcher {
  readonly queue: Queue.Queue<HeardEvent, ApiError | Cause.Done>
  readonly wanted: ObjectsWanted
  readonly sent: Map<string, number>
}

/** What a change says of itself, beyond what it moves. */
export interface ChangeOptions {
  /** The command that caused it, which the feed names to its client. */
  readonly command?: string
  /** The workspace can't tell what it moved: it sends no objects with it. */
  readonly unknown?: boolean
}

export type FakeWorkspace = ReturnType<typeof makeFakeWorkspace>

export const makeFakeWorkspace = () => {
  const workspaceId = `home_${hex(1)}`
  let cursor = 0
  let made = 0
  const logs = new Map<string, number>()
  const checkpoints = new Map<string, string>()
  const changes: Array<Change> = []
  let pending: Array<Change> = []
  const projects = new Map<string, Project>()
  const tasks = new Map<string, Task>()
  const threads = new Map<string, Thread>()
  const items = new Map<string, Item>()
  const atOf = new Map<string, number>()
  const watchers = new Set<Watcher>()
  const asked: Array<ReadonlyArray<CollectionAsk>> = []
  /** Whether reads are held back, and each held back, in the order asked. */
  let paused = false
  let gates: Array<Deferred.Deferred<void>> = []
  let projections: Projections | undefined
  /** Where each command's change was, by its id. */
  const applied = new Map<string, number>()

  const id = (prefix: string) => `${prefix}_${hex((made += 1))}`
  const time = () => new Date(Date.UTC(2026, 0, 1) + made * 1_000).toISOString()

  const change = (
    input: Omit<Change, 'cursor' | 'log' | 'sequence' | 'checkpoint' | 'command' | 'unknown'>,
    options: ChangeOptions = {},
  ) => {
    cursor += 1
    const log = input.projectId ?? workspaceId
    const sequence = (logs.get(log) ?? 0) + 1
    logs.set(log, sequence)
    const checkpoint = hex(cursor)
    checkpoints.set(`${log}:${sequence}`, checkpoint)
    for (const key of input.moves) atOf.set(key, cursor)
    if (options.command !== undefined) applied.set(options.command, cursor)
    const one: Change = { ...input, cursor, log, sequence, checkpoint, command: options.command, unknown: options.unknown === true }
    changes.push(one)
    pending.push(one)
    return one
  }

  const settledTotal = (projectId: string) =>
    [...tasks.values()].filter((task) => task.projectId === projectId && !task.gone && task.settledAt !== null).length

  const objectOf = (key: string): FeedObject => {
    const kind = key.slice(0, key.indexOf(':'))
    const of = key.slice(kind.length + 1)
    const at = atOf.get(key) ?? 0
    if (kind === 'card') {
      const task = tasks.get(of)
      if (task === undefined || task.gone) return { kind: 'gone', of: 'card', id: of, at }
      return taskCard({
        projectId: task.projectId,
        at,
        task: boardTask({ id: of, threadId: task.threadId, title: task.title, createdAt: task.createdAt, settledAt: task.settledAt }),
      })
    }
    if (kind === 'item') {
      const item = items.get(of)
      if (item === undefined || item.gone) return { kind: 'gone', of: 'item', id: of, at }
      return message({ id: of, threadId: item.threadId, sequence: item.sequence, at, text: item.text, withdrawn: item.withdrawn })
    }
    const project = projects.get(of)
    if (project === undefined) return { kind: 'gone', of: 'project', id: of, at }
    return listedProject({
      id: of,
      at,
      name: project.name,
      coordinatorThreadId: project.coordinatorThreadId,
      settledTotal: settledTotal(of),
    })
  }

  /** Every member of a collection now, in its order. */
  const fresh = (key: CollectionKey): ReadonlyArray<FeedObject> => {
    const keys =
      key.of === 'items'
        ? [...items.values()].filter((item) => item.threadId === key.threadId).map((item) => `item:${item.id}`)
        : key.of === 'projects'
          ? [...projects.keys()].map((one) => `project:${one}`)
          : [...tasks.values()].filter((task) => task.projectId === key.projectId).map((task) => `card:${task.id}`)
    return keys
      .map(objectOf)
      .flatMap((object) => {
        const place = placeIn(key, object)
        return place === undefined ? [] : [{ object, place }]
      })
      .toSorted((a, b) => comparePlaces(a.place, b.place))
      .map(({ object }) => object)
  }

  const positionsNow = (): FeedPositions => ({
    workspaceId,
    logs: [...logs].map(([log, sequence]) => ({ log, sequence, checkpoint: checkpoints.get(`${log}:${sequence}`) ?? null })),
  })

  /** What a watch is sent of a batch of changes: what each moved of what it asks, with the last of them that moved it. */
  const eventsFor = (batch: ReadonlyArray<Change>, watcher: Watcher): Array<HeardEvent> => {
    const kinds = new Set(watcher.wanted.kinds)
    const followed = new Set(watcher.wanted.threads ?? [])
    const going = batch.filter((one) => {
      if (one.sequence <= (watcher.sent.get(one.log) ?? 0)) return false
      watcher.sent.set(one.log, one.sequence)
      return true
    })
    const sent = new Map<number, Array<FeedObject>>()
    const lastFor = new Map<string, number>()
    for (const one of going) {
      if (one.unknown) continue
      const wanted = one.moves.filter((key) => {
        const kind = key.slice(0, key.indexOf(':'))
        return kinds.has(kind) && (kind !== 'item' || followed.has(items.get(key.slice('item:'.length))?.threadId ?? ''))
      })
      if (wanted.length > 0) sent.set(one.cursor, [])
      for (const key of wanted) {
        lastFor.delete(key)
        lastFor.set(key, one.cursor)
      }
    }
    for (const [key, at] of lastFor) sent.get(at)?.push(objectOf(key))
    return going.map((one): HeardEvent => ({
      _tag: 'Changed',
      cursor: one.cursor,
      log: one.log,
      sequence: one.sequence,
      checkpoint: one.checkpoint,
      aggregateType: one.aggregateType,
      aggregateId: one.aggregateId,
      projectId: one.projectId,
      threadId: one.threadId,
      ...(sent.has(one.cursor) ? { objects: sent.get(one.cursor) ?? [] } : {}),
      ...(one.command === undefined ? {} : { command: one.command }),
    }))
  }

  const page = (key: CollectionKey, before: CollectionPlace | undefined, limit: number | undefined) => {
    const all = fresh(key)
    const whole = key.of === 'open' || key.of === 'projects'
    const list = before === undefined || whole ? all : all.filter((object) => comparePlaces(placeIn(key, object) ?? [], before) < 0)
    const size = whole ? list.length : (limit ?? COLLECTION_PAGE.unsaid)
    const members = list.slice(Math.max(0, list.length - size))
    const first = members[0]
    return { members, from: list.length > members.length && first !== undefined ? (placeIn(key, first) ?? null) : null }
  }

  const readOne = (ask: CollectionAsk): CollectionRead => {
    const { key } = ask
    if (key.of === 'items' ? !threads.has(key.threadId) : key.of !== 'projects' && !projects.has(key.projectId)) return { _tag: 'NotFound' }
    const thread = key.of === 'items' ? threads.get(key.threadId) : undefined
    const version = thread?.version ?? null
    const log = key.of === 'items' ? (thread?.projectId ?? null) : key.of === 'projects' ? null : key.projectId
    const range = (restarted?: 'far' | 'version' | 'ahead' | 'whole'): CollectionRead => ({
      _tag: 'Range',
      ...page(key, ask.before, ask.limit),
      version,
      log,
      ...(restarted === undefined ? {} : { restarted }),
    })
    if (ask.since === undefined) return range()
    if (key.of !== 'items' || thread === undefined) return range('whole')
    if (ask.since.version !== thread.version) return range('version')
    if (ask.since.cursor > cursor) return range('ahead')
    const through = changes.filter((one) => one.cursor > (ask.since?.cursor ?? 0) && one.threadId === key.threadId)
    if (through.length > CATCHING_UP) return range('far')
    const moved = new Set(
      through.flatMap((one) =>
        one.moves.filter((moving) => moving.startsWith('item:') && items.get(moving.slice('item:'.length))?.threadId === key.threadId),
      ),
    )
    return { _tag: 'Changes', members: [...moved].map(objectOf), version, log }
  }

  const workspace: Workspace = {
    getCollections: (asks) =>
      Effect.suspend(() => {
        asked.push(asks)
        const answer: CollectionsRead = { cursor, positions: positionsNow(), collections: asks.map(readOne) }
        if (!paused) return Effect.succeed(answer)
        const gate = Deferred.makeUnsafe<void>()
        gates.push(gate)
        return Effect.as(Deferred.await(gate), answer)
      }),
    watchFrom: (positions, wanted) =>
      Stream.callback<HeardEvent, ApiError>((queue) =>
        Effect.gen(function* () {
          const watcher: Watcher = { queue, wanted, sent: new Map() }
          const first: Array<HeardEvent> = []
          for (const [log, sequence] of logs) {
            const at = positions.logs.find((one) => one.log === log)
            if (at !== undefined) watcher.sent.set(log, at.sequence)
            else if (sequence > 0) {
              const position = positionsNow().logs.find((one) => one.log === log) ?? null
              first.push({ _tag: 'SnapshotRequired', log, why: 'unheld', position })
              watcher.sent.set(log, sequence)
            }
          }
          Queue.offerAllUnsafe(queue, [...first, ...eventsFor(changes, watcher)])
          watchers.add(watcher)
          yield* Effect.addFinalizer(() => Effect.sync(() => void watchers.delete(watcher)))
        }),
      ),
    projections: Effect.sync(() => projections),
  }

  const thread = (projectId: string) => {
    const one: Thread = { id: id('thread'), projectId, version: 1, next: 1 }
    threads.set(one.id, one)
    return one.id
  }

  const taskOf = (taskId: string) => {
    const task = tasks.get(taskId)
    if (task === undefined) throw new Error(`No task ${taskId}`)
    return task
  }

  const cardChange = (task: Task, options: ChangeOptions | undefined) =>
    change(
      {
        aggregateType: 'card',
        aggregateId: task.id,
        projectId: task.projectId,
        threadId: task.threadId,
        moves: [`card:${task.id}`, `project:${task.projectId}`],
      },
      options,
    )

  return {
    workspace,
    workspaceId,
    cursor: () => cursor,
    fresh,
    /** What each call of `GetCollections` asked, in order. */
    asked: () => asked,
    watching: () => watchers.size,
    /** Every watch has taken all it was sent. */
    drained: () => [...watchers].every((watcher) => Queue.sizeUnsafe(watcher.queue) === 0),
    /** The threads each watch follows. */
    followed: () => [...watchers].map((watcher) => watcher.wanted.threads ?? []),
    tasks: () => [...tasks.values()].filter((task) => !task.gone).map((task) => task.id),
    threads: () => [...threads.keys()],
    itemsOf: (threadId: string) => [...items.values()].filter((item) => item.threadId === threadId && !item.gone).map((item) => item.id),
    projects: () => [...projects.keys()],
    threadOf: (taskId: string) => taskOf(taskId).threadId,
    coordinatorOf: (projectId: string) => projects.get(projectId)?.coordinatorThreadId,

    /** Sends every change made since the last, as one batch, to every watch. */
    deliver() {
      const batch = pending
      pending = []
      for (const watcher of watchers) Queue.offerAllUnsafe(watcher.queue, eventsFor(batch, watcher))
      return batch.length
    },
    /** Reads answer only once let go: as made when asked, landing behind what the feed sends meanwhile. */
    pauseReads() {
      paused = true
    },
    /** The reads held back answer, in the order asked, or in the order given (`order`, of those in the order asked). */
    resumeReads(order: <A>(held: ReadonlyArray<A>) => ReadonlyArray<A> = (held) => held) {
      const held = gates
      paused = false
      gates = []
      for (const gate of order(held)) Deferred.doneUnsafe(gate, Exit.void)
    },
    /** How many reads are held back. */
    readsHeld: () => gates.length,
    /** Every watch ends, as a connection that closed: a client watches again from where it stands. */
    endWatches() {
      for (const watcher of watchers) Queue.endUnsafe(watcher.queue)
    },
    /** Every watch is refused whole, where it stands another database's: a client starts over. */
    refuseWatches() {
      const refused = new ApiError({
        reason: 'SnapshotRequired',
        message: 'Read again from the start.',
        code: { _tag: 'SnapshotRequired', why: 'elsewhere' },
      })
      for (const watcher of watchers) Queue.failCauseUnsafe(watcher.queue, Cause.fail(refused))
    },
    /** Every watch is told a log can't be gone on with, and goes on from where it is now; `elsewhere`, every log. */
    restartLog(log: string, why: 'moved' | 'too_old' | 'elsewhere' = 'moved') {
      const position = positionsNow().logs.find((one) => one.log === log) ?? null
      for (const watcher of watchers) {
        watcher.sent.set(log, logs.get(log) ?? 0)
        Queue.offerUnsafe(watcher.queue, { _tag: 'SnapshotRequired', log, why, position })
      }
    },
    setProjections(said: Projections) {
      projections = said
    },

    addProject(name = 'Project', options?: ChangeOptions) {
      const projectId = `proj_${hex((made += 1))}`
      logs.set(projectId, 0)
      projects.set(projectId, { id: projectId, name, coordinatorThreadId: thread(projectId) })
      change({ aggregateType: 'project', aggregateId: projectId, projectId, threadId: null, moves: [`project:${projectId}`] }, options)
      return projectId
    },
    renameProject(projectId: string, name: string, options?: ChangeOptions) {
      const project = projects.get(projectId)
      if (project !== undefined) project.name = name
      change({ aggregateType: 'project', aggregateId: projectId, projectId, threadId: null, moves: [`project:${projectId}`] }, options)
    },
    addTask(projectId: string, title = 'Task', options?: ChangeOptions) {
      const task: Task = {
        id: id('task'),
        projectId,
        threadId: thread(projectId),
        title,
        createdAt: time(),
        settledAt: null,
        gone: false,
        titles: [],
      }
      tasks.set(task.id, task)
      task.titles.push({ cursor: cardChange(task, options).cursor, title })
      return task.id
    },
    rename(taskId: string, title: string, options?: ChangeOptions) {
      const task = taskOf(taskId)
      task.title = title
      task.titles.push({ cursor: cardChange(task, options).cursor, title })
    },
    /** Where a command's change was; undefined for one the workspace never had. */
    appliedAt: (commandId: string) => applied.get(commandId),
    /** The titles a task had from a change on: as it stood there, and each it had since. */
    titlesSince(taskId: string, at: number) {
      const titles = taskOf(taskId).titles
      const first = titles.findLastIndex((one) => one.cursor <= at)
      return titles.slice(Math.max(0, first)).map((one) => one.title)
    },
    settle(taskId: string, options?: ChangeOptions) {
      const task = taskOf(taskId)
      task.settledAt = time()
      made += 1
      cardChange(task, options)
    },
    reopen(taskId: string, options?: ChangeOptions) {
      const task = taskOf(taskId)
      task.settledAt = null
      cardChange(task, options)
    },
    remove(taskId: string, options?: ChangeOptions) {
      const task = taskOf(taskId)
      task.gone = true
      cardChange(task, options)
    },
    say(threadId: string, text = 'Hello', options?: ChangeOptions) {
      const one = threads.get(threadId)
      if (one === undefined) throw new Error(`No thread ${threadId}`)
      const item: Item = { id: id('item'), threadId, sequence: one.next, text, withdrawn: false, gone: false }
      one.next += 1
      items.set(item.id, item)
      change({ aggregateType: 'user_input', aggregateId: item.id, projectId: one.projectId, threadId, moves: [`item:${item.id}`] }, options)
      return item.id
    },
    edit(itemId: string, text: string, options?: ChangeOptions) {
      const item = items.get(itemId)
      if (item === undefined) return
      item.text = text
      change(
        {
          aggregateType: 'user_input',
          aggregateId: itemId,
          projectId: threads.get(item.threadId)?.projectId ?? null,
          threadId: item.threadId,
          moves: [`item:${itemId}`],
        },
        options,
      )
    },
    withdraw(itemId: string, options?: ChangeOptions) {
      const item = items.get(itemId)
      if (item === undefined) return
      item.withdrawn = true
      change(
        {
          aggregateType: 'user_input',
          aggregateId: itemId,
          projectId: threads.get(item.threadId)?.projectId ?? null,
          threadId: item.threadId,
          moves: [`item:${itemId}`],
        },
        options,
      )
    },
    hide(itemId: string, options?: ChangeOptions) {
      const item = items.get(itemId)
      if (item === undefined) return
      item.gone = true
      change(
        {
          aggregateType: 'thread_item',
          aggregateId: itemId,
          projectId: threads.get(item.threadId)?.projectId ?? null,
          threadId: item.threadId,
          moves: [`item:${itemId}`],
        },
        options,
      )
    },
    /** The conversation rewritten, as an undo: its newest item goes and its version moves, which no object says. */
    rewrite(threadId: string, options?: ChangeOptions) {
      const one = threads.get(threadId)
      if (one === undefined) return
      one.version += 1
      const last = [...items.values()].filter((item) => item.threadId === threadId && !item.gone).at(-1)
      if (last !== undefined) last.gone = true
      change(
        {
          aggregateType: 'thread',
          aggregateId: threadId,
          projectId: one.projectId,
          threadId,
          moves: last === undefined ? [] : [`item:${last.id}`],
        },
        options,
      )
    },
    /** A change to a thread that moves none of its items, as its agent starting a turn. */
    touch(threadId: string, options?: ChangeOptions) {
      const one = threads.get(threadId)
      if (one === undefined) return
      change({ aggregateType: 'provider_session', aggregateId: id('session'), projectId: one.projectId, threadId, moves: [] }, options)
    },
  }
}
