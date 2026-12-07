import { type QueryClient, useQuery } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import type { BoardSnapshot, BoardTask } from '@althar/contracts'

import { type Client, messageOf } from '../../data/client'
import { keys, reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { markArrived } from './arrived'
import { type WorkActions, useWorkActions } from './useWorkActions'

/*
 * A project's board: every task it hasn't settled, the most recently
 * settled, and every call that waits on the person, as the runtime reads them
 * in one go. The window keeps it, and reads it again whenever something it
 * shows changes (`BOARD`, in the window's feed). From it the person answers
 * calls, accepts a pull request by merging it, or sends the work back to its
 * lead with a note.
 */

/**
 * Which of a task's heads the board stands at: its card and the calls it
 * waits on, as the board read them. A change elsewhere on the board leaves
 * it, so its head isn't read again; one to the task moves it.
 */
export const headVersion = (board: BoardSnapshot, task: BoardTask) => {
  const said = JSON.stringify([task, board.calls.filter((call) => call.taskId === task.taskId)])
  let hash = 0x811c9dc5
  for (let i = 0; i < said.length; i++) hash = Math.imul(hash ^ said.charCodeAt(i), 0x01000193)
  return (hash >>> 0).toString(36)
}

/** Reads ahead the head of every ready task with a pull request, as the board stands, so its dock opens with its files. */
export const readHeadsAhead = (client: Client, cache: QueryClient, board: BoardSnapshot | null) => {
  for (const task of board?.tasks ?? [])
    if (board !== null && task.phase === 'ready' && task.change !== null)
      void cache.prefetchQuery(reads(client).head(task.threadId, headVersion(board, task)))
}

export interface BoardModel extends WorkActions {
  /** The board as read, with the older settled tasks the person asked for added to its tasks. */
  readonly board: BoardSnapshot | null
  /** Whether settled tasks remain that the board hasn't loaded. */
  readonly moreSettled: boolean
  /** Loads the next page of settled tasks, older than the oldest it shows. */
  readonly showOlder: () => void
  /** Why the last page of older tasks didn't load. */
  readonly olderError: string | null
  /** Putting the project's line in the person's order. */
  readonly line: LineActions
}

/** What the person does to Up next's line of what waits for a free agent, and why the last of it failed. */
export interface LineActions {
  /** Puts a task at a place in the line, from 0: it fails where the runtime refused it. */
  readonly move: (taskId: string, to: number) => Promise<void>
  readonly oldestFirst: () => void
  /** Lets go of the turn Althar asked of a task's agent that waits for a place, by its thread: it leaves Up next. */
  readonly cancelTurn: (threadId: string) => void
  /**
   * Starts a task held back now, whatever is free, as the person's own start: it goes from Up next to Running at once, and
   * back, saying why, where the runtime refuses it.
   */
  readonly startAnyway: (taskId: string) => void
  readonly failed: string | null
}

/** A task started anyway, as shown from the press until a read says so: at work, out of Up next. */
const startedOf = (task: BoardTask): BoardTask => ({ ...task, queued: null, inLine: false, continues: false })

/** Settled tasks, most recent first. */
const recentFirst = (a: BoardTask, b: BoardTask) => (b.settledAt ?? '').localeCompare(a.settledAt ?? '') || b.taskId.localeCompare(a.taskId)

export const useBoard = (projectId: string): BoardModel => {
  const { client, cache } = useServices()
  const read = useQuery(reads(client).board(projectId))
  // A press's card stays busy until the board is read again after its answer: begun then, whatever was under way.
  const readAgain = useCallback(
    () =>
      cache
        .refetchQueries({ queryKey: keys.board(projectId), exact: true })
        .then(() => cache.getQueryData<BoardSnapshot>(keys.board(projectId))?.tasks),
    [cache, projectId],
  )
  const actions = useWorkActions(read.data?.tasks ?? null, readAgain)
  // Every settled task this project's board has shown, by id: settled work doesn't change, so what was shown stays as the snapshot moves on.
  const kept = useRef<{ projectId: string; tasks: Map<string, BoardTask> }>({ projectId, tasks: new Map() })
  const [loaded, setLoaded] = useState(0)
  const loading = useRef(false)
  const [olderError, setOlderError] = useState<string | null>(null)
  const [lineFailed, setLineFailed] = useState<string | null>(null)
  // The tasks started anyway, shown at work from the press until a read has them no longer waiting.
  const [anyway, setAnyway] = useState<ReadonlySet<string>>(new Set())
  const lined = (go: () => Promise<void>) => {
    setLineFailed(null)
    return go().catch((error: unknown) => {
      setLineFailed(messageOf(error))
      throw error
    })
  }
  const snapshot = read.data ?? null
  const begun = snapshot === null ? [] : [...anyway].filter((id) => snapshot.tasks.find((task) => task.taskId === id)?.queued == null)
  if (begun.length > 0) setAnyway((now) => new Set([...now].filter((id) => !begun.includes(id))))
  const unstart = (taskId: string) =>
    setAnyway((now) => {
      const next = new Set(now)
      next.delete(taskId)
      return next
    })
  const readBoard = useMemo(() => {
    if (snapshot === null) return null
    if (kept.current.projectId !== projectId) kept.current = { projectId, tasks: new Map() }
    const have = new Set(snapshot.tasks.map((task) => task.taskId))
    for (const task of snapshot.tasks) if (task.phase === 'settled') kept.current.tasks.set(task.taskId, task)
    // A task the snapshot has again (reopened) is its own.
    const more = [...kept.current.tasks.values()].filter((task) => !have.has(task.taskId))
    return more.length === 0 ? snapshot : { ...snapshot, tasks: [...snapshot.tasks, ...more] }
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- `loaded` says pages were added to `kept`
  }, [snapshot, projectId, loaded])
  // The board as the person's presses left it: a card Done or kept for later moved at once. Older pages go by the board as read.
  const { over } = actions
  const board = useMemo(
    () =>
      readBoard === null
        ? null
        : {
            ...readBoard,
            tasks: over(readBoard.tasks).map((task) => (anyway.has(task.taskId) && task.queued !== null ? startedOf(task) : task)),
          },
    [readBoard, over, anyway],
  )
  const settled = readBoard?.tasks.filter((task) => task.phase === 'settled').toSorted(recentFirst) ?? []
  const oldest = settled.at(-1)
  const showOlder = () => {
    if (oldest?.settledAt == null || loading.current) return
    loading.current = true
    setOlderError(null)
    client.getOlderSettled(projectId, oldest.settledAt, oldest.taskId).then(
      (page) => {
        loading.current = false
        if (kept.current.projectId !== projectId) return
        for (const task of page) kept.current.tasks.set(task.taskId, task)
        // Older work shown, not work settling now: nothing moves into Settled for it.
        markArrived(page.map((task) => task.taskId))
        setLoaded((n) => n + 1)
      },
      (error: unknown) => {
        loading.current = false
        setOlderError(messageOf(error))
      },
    )
  }
  useEffect(() => readHeadsAhead(client, cache, board), [client, cache, board])
  return {
    ...actions,
    board,
    moreSettled: readBoard !== null && settled.length < readBoard.settledTotal,
    // oxlint-disable-next-line althar/press-at-once -- A read, not a press: older work shows as it comes (showOlder).
    showOlder,
    olderError,
    line: {
      move: (taskId, to) => lined(() => client.moveInLine({ taskId, to })),
      oldestFirst: () => void lined(() => client.lineOldestFirst({ projectId })).catch(() => undefined),
      // Stopping its lead's turn between turns lets go of the one that waits (`Interrupt`).
      cancelTurn: (threadId) => void lined(() => client.interrupt({ threadId })).catch(() => undefined),
      startAnyway: (taskId) => {
        setAnyway((now) => new Set(now).add(taskId))
        void lined(async () => {
          // Nothing of it waited any more: it shows as the board reads it.
          if (!(await client.startAnyway({ taskId }))) unstart(taskId)
        }).catch(() => unstart(taskId))
      },
      failed: lineFailed,
    },
    error: actions.error ?? (read.error === null ? null : messageOf(read.error)),
  }
}
