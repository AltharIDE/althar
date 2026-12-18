import { useMemo } from 'react'

import { type BoardSnapshot, type BoardTask, type CardObject, codedError, type HomeCall, type HomeTask } from '@althar/contracts'
import type { Board, HeldPart, HomeScreen } from '@althar/client-store'

import { messageOf } from './client'
import { useServices } from './Services'
import { sameBoard, useHeld, useView } from './synced'

/*
 * A project's board and Home as the window's store holds them (data/synced.ts), in the shapes their screens draw: a
 * board's tasks and calls (`BoardSnapshot`), Home's across the projects (`HomeTask`, `HomeCall`). What the store holds
 * shows at once; nothing shows before the first read, never an empty board; a read that failed, or a project the workspace
 * hasn't, says so.
 */

/**
 * What a screen says of a part the workspace answered for that it can't show: sent in a way this release doesn't know, as a
 * newer workspace's, or still short of what was asked. The store asks again in a moment.
 */
export const UNREADABLE = 'This workspace sent what this Althar can’t read. Update this one, then open it again.'

/**
 * Why what a screen holds of the store doesn't show: its read failed, as the workspace said why (`Synced.why`); it answered,
 * but with what the store can't hold, where there is no why; or the workspace has none of it. Null where it shows.
 */
export const heldError = (held: HeldPart, what: 'project' | 'task', why: unknown): string | null => {
  if (held.missing) return messageOf(codedError({ _tag: 'NotFound', what }))
  if (!held.failed || held.read) return null
  return why === undefined ? UNREADABLE : messageOf(why)
}

/** The titles of the tasks these cards show, by their ids. */
const titlesOf = (cards: ReadonlyArray<CardObject>): ReadonlyMap<string, string> =>
  new Map(cards.flatMap((card) => (card.task === null ? [] : [[card.task.taskId, card.task.title] as const])))

/**
 * A card names another task it waits for, the one that has its checkout or those holding the places among the agents at
 * work, by id alone (the runtime's `cardObject`): each is named here from that task's own card, where these cards hold it.
 */
const namedFrom =
  (titles: ReadonlyMap<string, string>) =>
  (task: BoardTask): BoardTask => {
    const titleOf = (one: { readonly taskId: string; readonly title: string }) =>
      one.title === '' ? (titles.get(one.taskId) ?? '') : one.title
    const wait = task.waitsForCheckout
    const holders = task.queued?.holders
    const unnamed = (wait?.why === 'taken' && wait.by.title === '') || (holders?.some((holder) => holder.title === '') ?? false)
    if (!unnamed) return task
    return {
      ...task,
      ...(wait?.why === 'taken' ? { waitsForCheckout: { ...wait, by: { ...wait.by, title: titleOf(wait.by) } } } : {}),
      ...(task.queued == null || holders === undefined
        ? {}
        : { queued: { ...task.queued, holders: holders.map((holder) => ({ ...holder, title: titleOf(holder) })) } }),
    }
  }

/** A board's cards as its screens draw them: the open first, oldest first, then the settled, newest first; null before the open are read. */
export const boardSnapshotOf = (board: Board): BoardSnapshot | null => {
  if (!board.openHeld.read) return null
  const cards = [...board.open, ...board.settled]
  const named = namedFrom(titlesOf(cards))
  return {
    cursor: 0,
    tasks: cards.flatMap((card) => (card.task === null ? [] : [named(card.task)])),
    // The project's own calls, its coordinator's questions, first; then each card's, in its order.
    calls: [...(board.own?.calls ?? []), ...cards.flatMap((card) => card.calls)],
    // Before the projects are read, as many as it holds.
    settledTotal: board.settledTotal ?? board.settled.length,
  }
}

/** What a board shows while the screen that calls it shows it, the store holding its cards: null before they are read. */
export interface StoredBoard {
  readonly board: BoardSnapshot | null
  /** Its settled cards: how much of them it holds, and so whether older ones remain. */
  readonly settled: HeldPart
  /** Why it doesn't show, where it doesn't. */
  readonly error: string | null
}

/** A project's board, held in the store while the screen shows it; none for no project. */
export const useStoredBoard = (projectId: string | null): StoredBoard => {
  const { synced } = useServices()
  useHeld(synced, projectId === null ? null : { of: 'open', projectId }, projectId === null ? null : { of: 'settled', projectId })
  const stored = useView(synced.screens.board(projectId ?? ''), sameBoard)
  const board = useMemo(() => (projectId === null ? null : boardSnapshotOf(stored)), [stored, projectId])
  const error = projectId === null ? null : heldError(stored.openHeld, 'project', synced.why({ of: 'open', projectId }))
  return { board, settled: stored.settledHeld, error }
}

/** A card's task with its project, as Home lists it, naming the tasks it waits for from Home's cards. */
const homeTaskOf =
  (named: (task: BoardTask) => BoardTask) =>
  (card: CardObject): ReadonlyArray<HomeTask> =>
    card.task === null ? [] : [{ ...named(card.task), projectId: card.projectId }]

/** The order the home lists its calls in: the first made first. */
const byCreated = (a: HomeCall, b: HomeCall) => a.createdAt.localeCompare(b.createdAt) || a.id.localeCompare(b.id)

/** Home's cards and calls as the store holds them: null before the projects and their open cards are read. */
export const homeOf = (home: HomeScreen): { readonly tasks: ReadonlyArray<HomeTask>; readonly calls: ReadonlyArray<HomeCall> } | null =>
  !home.held.read
    ? null
    : {
        tasks: home.cards.flatMap(homeTaskOf(namedFrom(titlesOf(home.cards)))),
        calls: home.calls.map(({ card, call }): HomeCall => ({ ...call, projectId: card.projectId })).toSorted(byCreated),
      }
