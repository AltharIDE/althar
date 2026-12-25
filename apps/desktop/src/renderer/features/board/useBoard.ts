import { words } from '@althar/words'
import type { QueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'

import { ApiError, type BoardSnapshot, type BoardTask, type CardObject } from '@althar/contracts'

import { useStoredBoard } from '../../data/boards'
import { type Client, messageOf, newCommandId } from '../../data/client'
import { reads } from '../../data/reads'
import { useServices } from '../../data/Services'
import { markArrived } from './arrived'
import { type WorkActions, useWorkActions } from './useWorkActions'

/*
 * A project's board: every task it hasn't settled, its settled ones newest
 * first, as many as the person has asked for, and every call that waits on the
 * person, as the window's store holds them (data/boards.ts), current with the
 * workspace. From it the person answers calls, accepts a pull request by merging
 * it, or sends the work back to its lead with a note.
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
  /** The board as the store holds it, the person's presses over it. */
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

/** A task started anyway, as shown from the press until the workspace says so: at work, out of Up next. */
const startedOf = (card: CardObject): CardObject =>
  card.task === null ? card : { ...card, task: { ...card.task, queued: null, inLine: false, continues: false } }

/** Start anyway answered that nothing of the task waited any more: its press goes back at once, as one the workspace refused. */
const NOTHING_WAITED = new ApiError({ reason: 'NothingWaited', message: words.app.projects.boardView.nothingWaited })

export const useBoard = (projectId: string): BoardModel => {
  const { client, cache, synced } = useServices()
  const { board, settled, error } = useStoredBoard(projectId)
  const actions = useWorkActions(board?.tasks ?? null)
  const [olderError, setOlderError] = useState<string | null>(null)
  const [lineFailed, setLineFailed] = useState<string | null>(null)
  const loading = useRef(false)
  const lined = (go: () => Promise<void>) => {
    setLineFailed(null)
    return go().catch((failure: unknown) => {
      setLineFailed(messageOf(failure))
      throw failure
    })
  }
  const shownSettled = board?.tasks.filter((task) => task.phase === 'settled').length ?? 0
  const showOlder = () => {
    if (loading.current || settled.whole) return
    loading.current = true
    setOlderError(null)
    const before = new Set(board?.tasks.map((task) => task.taskId))
    synced.older({ of: 'settled', projectId }).then(
      () => {
        loading.current = false
        // Older work shown, not work settling now: nothing moves into Settled for it.
        const now = synced.screens.board(projectId).getSnapshot().settled
        markArrived(now.flatMap((card) => (card.task === null || before.has(card.id) ? [] : [card.id])))
      },
      (failure: unknown) => {
        loading.current = false
        setOlderError(messageOf(failure))
      },
    )
  }
  useEffect(() => readHeadsAhead(client, cache, board), [client, cache, board])
  return {
    ...actions,
    board,
    moreSettled: board !== null && !settled.whole && shownSettled < board.settledTotal,
    // oxlint-disable-next-line althar/press-at-once -- A read, not a press: older work shows as it comes (showOlder).
    showOlder,
    olderError,
    line: {
      move: (taskId, to) => lined(() => client.moveInLine({ taskId, to })),
      oldestFirst: () => void lined(() => client.lineOldestFirst({ projectId })).catch(() => undefined),
      // Stopping its lead's turn between turns lets go of the one that waits (`Interrupt`).
      cancelTurn: (threadId) => void lined(() => client.interrupt({ threadId })).catch(() => undefined),
      // At work from the press, held over its card in the store until the workspace says so; back where the runtime refuses it.
      startAnyway: (taskId) => {
        const commandId = newCommandId()
        void lined(() =>
          synced
            .press(
              { commandId, edits: [{ kind: 'card', id: taskId, to: (card) => (card?.kind === 'card' ? startedOf(card) : null) }] },
              async () => {
                // Nothing of it waited any more: it shows as the board has it.
                if (!(await client.startAnyway({ commandId, taskId }))) throw NOTHING_WAITED
              },
            )
            .catch((failure: unknown) => {
              if (failure !== NOTHING_WAITED) throw failure
            }),
        ).catch(() => undefined)
      },
      failed: lineFailed,
    },
    error: actions.error ?? error,
  }
}
