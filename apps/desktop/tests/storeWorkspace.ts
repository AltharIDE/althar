import type { Workspace } from '@althar/client-store'
import {
  type BoardCall,
  type BoardSnapshot,
  type BoardTask,
  type CardObject,
  type CollectionAsk,
  type CollectionRead,
  type CoordinatorSnapshot,
  type FeedObject,
  type HeardEvent,
  type HomeSnapshot,
  type ProjectSummary,
  type ThreadItem,
  type ThreadSnapshot,
  type WatchEvent,
} from '@althar/contracts'
import { Cause, Effect, Queue, Stream } from 'effect'

import type { Client } from '../src/renderer/data/client'

/*
 * The workspace a fake client's store reads (data/synced.ts), made of the reads a test gives the fake client, as its screens
 * read them before the store: a project's cards from its board and from Home (`getBoard`, `getHome`), its older settled
 * ones a page at a time (`getOlderSettled`), a thread's items from the thread (`getThread`) or, for a coordinator's, its
 * project's conversation where its view is whole (`getCoordinator`), and the projects as listed (`listProjects`). Each collection is read whole,
 * as it is now, whatever was asked: one asked since a place is read again from its newest (`restarted: 'whole'`), so a
 * test changes a read and emits a change, as it did before the store. A change emitted comes with no objects, as from a
 * workspace that sends none, so the store reads what it touched again; `emitMoved` and `emitItem` send a card's change and an
 * item's as a workspace that sends objects does.
 *
 * The feed is what the test emits of the logs: each change at the next place in its log, after every read so far, so the
 * store takes it, however many a test emits at one place; and what happens now goes to the client's `watchLive`.
 */

const WORKSPACE_ID = `home_${'1'.repeat(32)}`

/** What a test emits that is of the logs, not of what happens now: the store hears these. */
export const ofTheLogs = (event: WatchEvent) => event._tag === 'Changed' || event._tag === 'SnapshotRequired'

export const storeWorkspaceOf = (client: () => Client) => {
  // Where the workspace's one order stands: every read is as new as it, and each change emitted comes after.
  let cursor = 1_000
  const sequences = new Map<string, number>()
  const feed = Effect.runSync(Queue.unbounded<HeardEvent, Cause.Done>())
  // Each project's settled count as its board last said it, so the projects are read again without its board.
  const settledTotals = new Map<string, number>()

  const card = (projectId: string, task: BoardTask, calls: ReadonlyArray<BoardCall>, onHome: boolean): CardObject => ({
    kind: 'card',
    id: task.taskId,
    projectId,
    at: cursor,
    task,
    calls: calls.filter((call) => call.taskId === task.taskId),
    onHome,
    settled: task.phase === 'settled',
    turnsAt: null,
  })

  /** A project's cards as its board and Home have them: its own, its tasks', and those of calls on a task neither shows. */
  const cardsOf = (projectId: string, board: BoardSnapshot, home: HomeSnapshot): ReadonlyArray<CardObject> => {
    const onHome = new Set(home.tasks.map((task) => task.taskId))
    const homeCalls = home.calls.filter((call) => call.projectId === projectId)
    const calls = [...board.calls, ...homeCalls.filter((call) => !board.calls.some((one) => one.id === call.id))]
    const tasks = [
      ...board.tasks,
      ...home.tasks.filter((task) => task.projectId === projectId && !board.tasks.some((one) => one.taskId === task.taskId)),
    ]
    const shown = new Set(tasks.map((task) => task.taskId))
    const elsewhere = [...new Set(calls.flatMap((call) => (call.taskId === null || shown.has(call.taskId) ? [] : [call.taskId])))]
    return [
      {
        kind: 'card',
        id: projectId,
        projectId,
        at: cursor,
        task: null,
        calls: calls.filter((call) => call.taskId === null),
        onHome: false,
        settled: false,
        turnsAt: null,
        // The issue drafts its settled tasks left, which its own card carries.
        ...(board.drafts === undefined ? {} : { drafts: board.drafts }),
      },
      ...tasks.map((task) => card(projectId, task, calls, onHome.has(task.taskId))),
      ...elsewhere.map((taskId): CardObject => ({
        kind: 'card',
        id: taskId,
        projectId,
        at: cursor,
        task: null,
        calls: calls.filter((call) => call.taskId === taskId),
        onHome: true,
        settled: false,
        turnsAt: null,
      })),
    ]
  }

  const projectOf = (project: ProjectSummary, settledTotal: number): FeedObject => ({
    kind: 'project',
    id: project.id,
    at: cursor,
    project,
    settledTotal,
  })

  // Each project's settled members sent, newest and older pages alike, to say where its settled cards reach the start.
  const settledSent = new Map<string, Set<string>>()
  const sentSettled = (projectId: string, cards: ReadonlyArray<CardObject>) => {
    const sent = settledSent.get(projectId) ?? new Set()
    for (const one of cards) sent.add(one.id)
    settledSent.set(projectId, sent)
    return sent.size
  }

  /**
   * The thread a thread's items are read from, whole, as the workspace's collection of them is: a task's, or the coordinator's
   * of a project listed. A coordinator's read is of its view, cut at its mark where one is: a test that cuts it gives the
   * whole thread as the thread's read (`getThread`, its view's version as the conversation's), or the store would hold
   * only what the view shows, which no workspace's does.
   */
  const threadOf = async (threadId: string): Promise<ThreadSnapshot | CoordinatorSnapshot | undefined> => {
    const thread = await client().getThread({ threadId })
    if (thread?.threadId === threadId) return thread
    for (const project of (await client().listProjects())?.projects ?? []) {
      const coordinator = await client().getCoordinator({ projectId: project.id })
      if (coordinator?.threadId !== threadId) continue
      if (coordinator.view.from === null) return coordinator
      const cut = new Error(`The coordinator's view of ${threadId} is cut at its mark: give its whole thread as getThread's read of it.`)
      // Said where the test sees it: the store would only read it again in a moment.
      queueMicrotask(() => {
        throw cut
      })
      throw cut
    }
    return undefined
  }

  const itemsOf = (thread: ThreadSnapshot | CoordinatorSnapshot): ReadonlyArray<FeedObject> =>
    thread.items.map((item) => ({ kind: 'item', id: item.id, threadId: thread.threadId, at: cursor, item }))

  const versionOf = (thread: ThreadSnapshot | CoordinatorSnapshot) =>
    'view' in thread ? thread.view.version : (thread.conversationVersion ?? null)

  const read = async (
    ask: CollectionAsk,
    once: {
      board: (projectId: string) => Promise<BoardSnapshot>
      home: () => Promise<HomeSnapshot>
      listed: () => Promise<ReadonlyArray<ProjectSummary>>
      boardAsked: (projectId: string) => boolean
    },
  ): Promise<CollectionRead> => {
    const restarted = ask.since === undefined ? {} : { restarted: 'whole' as const }
    const key = ask.key
    switch (key.of) {
      case 'projects': {
        // As listed, and those Home's read names besides, as a workspace lists every project it has.
        const listed = [...(await once.listed()), ...((await once.home()).projects ?? [])].filter(
          (one, at, all) => all.findIndex((other) => other.id === one.id) === at,
        )
        // Each with its settled count, as its board says it: read where its board is read with it, or never was.
        const totalOf = async (projectId: string) =>
          once.boardAsked(projectId) || !settledTotals.has(projectId)
            ? (await once.board(projectId)).settledTotal
            : (settledTotals.get(projectId) ?? 0)
        const members = await Promise.all(listed.map(async (project) => projectOf(project, await totalOf(project.id))))
        return { _tag: 'Range', members, from: null, version: null, log: null, ...restarted }
      }
      case 'open': {
        const cards = cardsOf(key.projectId, await once.board(key.projectId), await once.home())
        return { _tag: 'Range', members: cards.filter((one) => !one.settled), from: null, version: null, log: key.projectId, ...restarted }
      }
      case 'settled': {
        if (ask.before !== undefined) {
          const [before, taskId] = ask.before
          const older = await client().getOlderSettled({ projectId: key.projectId, before: String(before), taskId: String(taskId) })
          const cards = (older?.tasks ?? []).map((task) => card(key.projectId, task, [], false))
          const oldest = cards.at(-1)?.task
          const total = settledTotals.get(key.projectId) ?? 0
          return {
            _tag: 'Range',
            members: cards,
            // It reaches the start once every one its board counts is sent, or there are none older.
            from:
              oldest == null || sentSettled(key.projectId, cards) >= total ? null : [oldest.settledAt ?? oldest.createdAt, oldest.taskId],
            version: null,
            log: key.projectId,
          }
        }
        const board = await once.board(key.projectId)
        const cards = cardsOf(key.projectId, board, await once.home()).filter((one) => one.settled)
        settledSent.set(key.projectId, new Set(cards.map((one) => one.id)))
        const oldest = cards
          .flatMap((one) => (one.task === null ? [] : [one.task]))
          .toSorted((a, b) => (a.settledAt ?? a.createdAt).localeCompare(b.settledAt ?? b.createdAt))[0]
        return {
          _tag: 'Range',
          members: cards,
          from: oldest === undefined || cards.length >= board.settledTotal ? null : [oldest.settledAt ?? oldest.createdAt, oldest.taskId],
          version: null,
          log: key.projectId,
          ...restarted,
        }
      }
      case 'items': {
        const thread = await threadOf(key.threadId)
        if (thread === undefined) return { _tag: 'NotFound' }
        if (ask.before !== undefined) {
          const before = Number(ask.before[0])
          const page =
            'view' in thread
              ? await client().getCoordinator({ projectId: thread.project.id, before, limit: ask.limit ?? 50 })
              : await client().getThread({ threadId: key.threadId, before, limit: ask.limit ?? 50 })
          return {
            _tag: 'Range',
            members: itemsOf(page),
            from: page.earlier && page.items.length > 0 ? [page.items[0]?.sequence ?? 0] : null,
            version: versionOf(page),
            log: thread.project.id,
          }
        }
        return {
          _tag: 'Range',
          members: itemsOf(thread),
          from: thread.earlier && thread.items.length > 0 ? [thread.items[0]?.sequence ?? 0] : null,
          version: versionOf(thread),
          log: thread.project.id,
          ...restarted,
        }
      }
    }
  }

  const workspace: Workspace = {
    getCollections: (asks) =>
      Effect.tryPromise({
        try: async () => {
          // As of where the workspace's order stands as it is asked: a change made while it is read comes after it.
          const at = cursor
          // A board and Home read once a call, however many of its collections are asked together.
          const boards = new Map<string, Promise<BoardSnapshot>>()
          let homeRead: Promise<HomeSnapshot> | undefined
          let listedRead: Promise<ReadonlyArray<ProjectSummary>> | undefined
          const once = {
            board: (projectId: string) => {
              const found = boards.get(projectId)
              if (found !== undefined) return found
              const made = onlyOnHome(projectId)
                .then((only) => (only ? undefined : client().getBoard({ projectId })))
                .then((board) => board ?? { cursor: 0, tasks: [], calls: [], settledTotal: 0 })
                .then((board) => {
                  settledTotals.set(projectId, board.settledTotal)
                  return board
                })
              boards.set(projectId, made)
              return made
            },
            boardAsked: (projectId: string) =>
              asks.some(({ key }) => (key.of === 'open' || key.of === 'settled') && key.projectId === projectId),
            home: () =>
              (homeRead ??= client()
                .getHome({})
                .then((read) => read ?? ({ tasks: [], calls: [] } as unknown as HomeSnapshot))),
            listed: () =>
              (listedRead ??= client()
                .listProjects()
                .then((read) => read?.projects ?? [])),
          }
          /**
           * A project Home's read names that the projects as listed don't: what Home shows of it is all it has, and a
           * board read of it would be a test's board of another.
           */
          const onlyOnHome = async (projectId: string) =>
            !(await once.listed()).some((one) => one.id === projectId) &&
            ((await once.home()).projects ?? []).some((one) => one.id === projectId)
          const collections = await Promise.all(asks.map((ask) => read(ask, once)))
          return { cursor: at, positions: { workspaceId: WORKSPACE_ID, logs: [] }, collections }
        },
        catch: (failure) => failure,
      }),
    watchFrom: () => Stream.fromQueue(feed),
    projections: Effect.succeed(undefined),
  }

  /** A change of the logs, as the test emits it, at the next place in its log and in the workspace's order. */
  const emit = (event: WatchEvent) => {
    if (event._tag !== 'Changed') return void Queue.offerUnsafe(feed, event)
    cursor += 1
    const sequence = (sequences.get(event.log) ?? 0) + 1
    sequences.set(event.log, sequence)
    Queue.offerUnsafe(feed, { ...event, cursor, sequence })
  }

  return {
    workspace,
    emit,
    /** Where the workspace's order stands: a read made now is as new as it. */
    cursor: () => cursor,
    /** A change of a thread's item, sent with the item as a workspace that sends objects does: the store takes it as it comes. */
    emitItem: (event: WatchEvent, item: ThreadItem) => {
      if (event._tag !== 'Changed' || event.threadId === null) return emit(event)
      emit({ ...event, objects: [{ kind: 'item', id: item.id, threadId: event.threadId, at: cursor + 1, item }] })
    },
    /**
     * A change of a card, sent with what it moved as a workspace that sends objects does: the card as its board reads it now,
     * or gone, and its project with its settled count. The store takes them as they come, and reads nothing again.
     */
    emitMoved: async (event: WatchEvent) => {
      if (event._tag !== 'Changed' || event.projectId === null) return emit(event)
      const projectId = event.projectId
      const board = (await client().getBoard({ projectId })) ?? { cursor: 0, tasks: [], calls: [], settledTotal: 0 }
      const home = (await client().getHome({})) ?? ({ tasks: [], calls: [] } as unknown as HomeSnapshot)
      settledTotals.set(projectId, board.settledTotal)
      const moved = cardsOf(projectId, board, home).find((one) => one.id === event.aggregateId)
      const project = (await client().listProjects())?.projects.find((one) => one.id === projectId)
      const objects: Array<FeedObject> = [moved ?? { kind: 'gone', of: 'card', id: event.aggregateId, at: cursor + 1 }]
      if (project !== undefined) objects.push(projectOf(project, board.settledTotal))
      emit({ ...event, objects })
    },
  }
}
