import { existsSync } from 'node:fs'

import type { ChangedSince, DiffFrom, DiffLook, DiffRanges, DiffRound } from '@althar/contracts'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import { treeOf } from '../../kit/git/git'
import { TurnCheckpoints } from '../../sessions/turns/snapshots'
import { contentOf } from '../../store/threads/itemContent'
import {
  baseOf,
  changedBetween,
  type ChangedFile,
  changedFiles,
  fileDiff,
  type FileDiff,
  uncommittedPaths,
} from '../../workspace/worktrees/diffs'
import type { QueriesKit } from './kit'

/*
 * A task's diff measured from a point other than its base (decisions: desktop-app § A diff since you looked): the
 * end of the turn its lead had ended when the person last opened the diff, or the start of a round. Each point is
 * the files Althar kept of the task's worktrees at that moment, a commit under a private ref that holds what wasn't
 * added too (sessions/turns/undo.ts); the diff goes from it to the files as they are now, read the same way
 * (`treeOf`). A point is offered only where every worktree of the task is still there to read and has its files kept
 * there, in the folder it is in now: never a part of the change shown as if it were all of it. Read from git and the
 * store's readers, never kept.
 */

/** The most rounds offered: the newest. */
const ROUNDS_SHOWN = 20

/** A turn of the task's lead, by its delivery: when it was asked, whether it ended, and the files kept of it. */
interface LeadTurn {
  readonly id: string
  readonly requestedAt: string
  readonly ended: boolean
  readonly checkpoints: string | null
}

type Worktree = Effect.Success<ReturnType<QueriesKit['worktreesOf']>>[number]

/** Why a point can't be offered, as `DiffRanges.missing` says it. */
type Missing = 'unkept' | 'moved' | 'gone'

const decodeCheckpoints = Schema.decodeUnknownOption(TurnCheckpoints)

/**
 * Where each worktree was at a turn's start (`before`) or end (`after`), by the ref Althar kept: every worktree's,
 * kept whole (ended, its end kept too), in the folder it is in now; or why not.
 */
export const keptAt = (
  turn: LeadTurn,
  side: 'before' | 'after',
  worktrees: ReadonlyArray<Pick<Worktree, 'workspaceId' | 'path'>>,
): ReadonlyMap<string, string> | Missing => {
  if (turn.checkpoints === null) return 'unkept'
  let parsed: unknown
  try {
    parsed = JSON.parse(turn.checkpoints)
  } catch {
    return 'unkept'
  }
  const points = decodeCheckpoints(parsed)
  if (points._tag === 'None' || points.value.length === 0) return 'unkept'
  const refs = new Map<string, string>()
  for (const worktree of worktrees) {
    const point = points.value.find((one) => one.id === worktree.workspaceId)
    if (point === undefined) return 'unkept'
    if (point.path !== worktree.path) return 'moved'
    // An ended turn whose end wasn't kept was cut short as it was kept: its start isn't trusted either.
    if (turn.ended && point.after === undefined) return 'unkept'
    const snapshot = side === 'before' ? point.before : point.after
    if (snapshot === undefined) return 'unkept'
    refs.set(worktree.workspaceId, snapshot.ref)
  }
  return refs
}

/** A file as the task's Changes view names it: under its worktree's slug, in a task of several. */
const named = (several: boolean, slug: string, file: ChangedFile): ChangedFile =>
  several ? { ...file, path: `${slug}/${file.path}`, from: file.from === null ? null : `${slug}/${file.from}` } : file

/** The first line of what was said, as a round is named by it. */
const firstLine = (text: string) => text.trim().split('\n')[0]?.trim() ?? ''

export const diffRangeReads = ({ run, onReaders, worktreesOf }: QueriesKit) => {
  /** Whether a worktree can be read: made from a base, and still in its folder. */
  const canRead = (worktree: Worktree) => worktree.baseCommit !== null && existsSync(worktree.path)

  /** The task's worktrees here that can be read, as its whole change is read. */
  const readable = (taskId: string) => Effect.map(worktreesOf(taskId), (worktrees) => worktrees.filter(canRead))

  /** Every worktree of the task here, as a point is read: refused where one can't be, so none is left out of the range. */
  const everyWorktree = (taskId: string) =>
    Effect.gen(function* () {
      const worktrees = yield* worktreesOf(taskId)
      if (!worktrees.every(canRead)) return yield* new NotFound({ kind: 'task’s worktree', id: taskId })
      return worktrees
    })

  /** Its lead's turns, oldest first, those taken back aside. */
  const turnsOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<{ id: string; requestedAt: string; state: string; checkpoints: string | null }>`
        SELECT d.id, d.requested_at, d.state, d.checkpoints FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
        WHERE t.task_id = ${taskId} AND t.kind = 'task' AND d.undone_at IS NULL
        ORDER BY d.requested_at, d.rowid`
      return rows.map(({ state, ...row }): LeadTurn => ({ ...row, ended: state !== 'pending' && state !== 'delivered' }))
    })

  /** What changed in one worktree from a ref Althar kept to its files now, and how many files of its whole change changed only before. */
  const sinceIn = (worktree: Worktree, ref: string) =>
    Effect.gen(function* () {
      const now = yield* treeOf(worktree.path)
      const base = yield* baseOf(worktree.path, worktree.baseRef, worktree.baseCommit ?? '')
      const [since, whole, dirty] = yield* Effect.all(
        [changedBetween(worktree.path, ref, now), changedFiles(worktree.path, base), uncommittedPaths(worktree.path)],
        { concurrency: 'unbounded' },
      )
      // What isn't committed yet, against the worktree's HEAD as the whole change reads it: only commits go up, whatever
      // the range, and a file put back to its base without a commit is in the range but not in the whole change.
      const paths = new Set(since.map((file) => file.path))
      return {
        files: since.map((file) => ({ ...file, uncommitted: dirty.has(file.path) || (file.from !== null && dirty.has(file.from)) })),
        earlier: whole.filter((file) => !paths.has(file.path)).length,
      }
    })

  /** What changed in every worktree of the task since the refs kept of them: their files named as the Changes view names them. */
  const sinceRefs = (worktrees: ReadonlyArray<Worktree>, refs: ReadonlyMap<string, string>) =>
    Effect.gen(function* () {
      const several = worktrees.length > 1
      const each = yield* Effect.forEach(
        worktrees,
        (worktree) =>
          Effect.map(sinceIn(worktree, refs.get(worktree.workspaceId) ?? ''), (since) => ({
            files: since.files.map((file) => named(several, worktree.slug, file)),
            earlier: since.earlier,
          })),
        { concurrency: 'unbounded' },
      )
      return {
        files: each.flatMap((one) => one.files).toSorted((a, b) => (a.path < b.path ? -1 : 1)),
        earlier: each.reduce((sum, one) => sum + one.earlier, 0),
      } satisfies ChangedSince
    })

  /** The refs a point names, for every worktree: refused where the point isn't one the task offers, so no partial range is read. */
  const refsFor = (taskId: string, worktrees: ReadonlyArray<Worktree>, from: Exclude<DiffFrom, { kind: 'base' }>) =>
    Effect.gen(function* () {
      const turn = (yield* turnsOf(taskId)).find((one) => one.id === from.turn)
      const refs = turn === undefined ? 'unkept' : keptAt(turn, from.kind, worktrees)
      if (typeof refs === 'string') return yield* new NotFound({ kind: 'turn’s kept files', id: from.turn })
      return refs
    })

  /** The files a task changed from a point to its worktrees now; from its base, the whole change. */
  const changedSince = (taskId: string, from: DiffFrom | undefined) =>
    Effect.gen(function* () {
      const worktrees = yield* readable(taskId)
      if (from === undefined || from.kind === 'base') {
        const several = worktrees.length > 1
        const each = yield* Effect.forEach(worktrees, (worktree) =>
          Effect.flatMap(baseOf(worktree.path, worktree.baseRef, worktree.baseCommit ?? ''), (base) =>
            Effect.map(changedFiles(worktree.path, base), (files) => files.map((file) => named(several, worktree.slug, file))),
          ),
        )
        return { files: each.flat().toSorted((a, b) => (a.path < b.path ? -1 : 1)), earlier: 0 } satisfies ChangedSince
      }
      const every = yield* everyWorktree(taskId)
      return yield* sinceRefs(every, yield* refsFor(taskId, every, from))
    })

  /** One file's diff from a point the task offers to its worktree now: only a file changed since, named as the list names it. */
  const fileSince = (taskId: string, path: string, from: Exclude<DiffFrom, { kind: 'base' }>) =>
    Effect.gen(function* () {
      const worktrees = yield* everyWorktree(taskId)
      const several = worktrees.length > 1
      const slash = path.indexOf('/')
      const worktree = several ? worktrees.find((one) => one.slug === path.slice(0, slash)) : worktrees[0]
      if (worktree === undefined) return yield* new NotFound({ kind: 'task’s worktree', id: taskId })
      const inside = several ? path.slice(slash + 1) : path
      const refs = yield* refsFor(taskId, worktrees, from)
      const now = yield* treeOf(worktree.path)
      const diff = yield* fileDiff(worktree.path, refs.get(worktree.workspaceId) ?? '', inside, now)
      return { ...diff, file: named(several, worktree.slug, diff.file) } satisfies FileDiff
    })

  /** What each round of the task's lead was asked, by the turn it began with: the person's words, a review's findings, or news. */
  const roundsOf = (taskId: string, turns: ReadonlyArray<LeadTurn>) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // Each settling of a review's findings, and how many the review it settles found.
      const settles = yield* sql<{ admittedAt: string; endedAt: string | null; findings: number }>`
        SELECT a.admitted_at, a.ended_at, (
          SELECT count(*) FROM findings f WHERE f.state <> 'dismissed' AND f.review_attempt_id = (
            SELECT b.id FROM node_attempts b JOIN nodes m ON m.id = b.node_id
            WHERE m.execution_id = n.execution_id AND m.node_key = 'review' AND b.admitted_at <= a.admitted_at
            ORDER BY b.admitted_at DESC, b.rowid DESC LIMIT 1)) AS findings
        FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${taskId} AND n.node_key = 'settle'
        ORDER BY a.admitted_at`
      // What each turn was given, in order: who wrote it, whether it is news, and the person's message as the thread shows it.
      const given =
        turns.length === 0
          ? []
          : yield* sql<{ deliveryId: string; body: string; origin: string; author: string; content: string | null }>`
              SELECT di.delivery_id, u.body, u.input_origin AS origin, a.kind AS author, (SELECT i.content FROM thread_items i
                WHERE i.user_input_id = u.id AND i.kind = 'user_message' AND i.undone_at IS NULL LIMIT 1) AS content
              FROM turn_delivery_inputs di JOIN user_inputs u ON u.id = di.user_input_id JOIN actors a ON a.id = u.author_actor_id
              WHERE di.delivery_id IN ${sql.in(turns.map((turn) => turn.id))} ORDER BY di.delivery_id, di.position`
      const rounds: Array<DiffRound & { readonly index: number }> = []
      const settled = new Set<number>()
      for (const [index, turn] of turns.entries()) {
        const inputs = given.filter((one) => one.deliveryId === turn.id)
        // The person's own message, as the thread shows it: their round, named by its first line.
        const message = inputs.flatMap((one) => {
          const content = one.author !== 'person' || one.content === null ? undefined : contentOf('user_message', one.content)
          return content === undefined ? [] : [content]
        })
        if (message.length > 0) {
          const text = firstLine(message.find((one) => (one.text ?? '').trim() !== '')?.text ?? '')
          const comments = message.reduce((sum, one) => sum + (one.comments?.length ?? 0), 0)
          rounds.push({ index, turn: turn.id, at: turn.requestedAt, ask: { kind: 'person', text, comments } })
          continue
        }
        const news = inputs.find((one) => one.origin === 'news')
        if (news !== undefined) {
          rounds.push({ index, turn: turn.id, at: turn.requestedAt, ask: { kind: 'news', text: firstLine(news.body) } })
          continue
        }
        // The first turn a settling runs in begins its round.
        const settle = settles.findIndex(
          (one, at) => !settled.has(at) && one.admittedAt <= turn.requestedAt && (one.endedAt === null || one.endedAt >= turn.requestedAt),
        )
        if (settle === -1) continue
        settled.add(settle)
        rounds.push({ index, turn: turn.id, at: turn.requestedAt, ask: { kind: 'review', findings: settles[settle]?.findings ?? 0 } })
      }
      return rounds
    })

  /**
   * The points the task's diff can be measured from besides its base: since the person last looked, where it changed
   * since, and its rounds that were kept whole; and why any other isn't offered. With `looked`, since that look, as
   * SeeTaskDiff answered it as the diff opened (null, none); without, since the look kept last.
   */
  const diffRanges = (taskId: string, looked: DiffLook | null | undefined) =>
    Effect.gen(function* () {
      const none: DiffRanges = { seen: null, rounds: [], answered: false, missing: null }
      const sql = yield* SqlClient.SqlClient
      const worktrees = yield* worktreesOf(taskId)
      if (!worktrees.some(canRead)) return none
      const turns = yield* turnsOf(taskId)
      const rounds = yield* roundsOf(taskId, turns)
      // The look the diff open now is measured from, as its opening was answered; else the one kept last.
      const [kept] =
        looked === undefined
          ? yield* sql<{ seenAt: string; turnId: string | null }>`SELECT seen_at, turn_id FROM task_diff_seen WHERE task_id = ${taskId}`
          : []
      const look = looked === undefined ? kept : looked === null ? undefined : { seenAt: looked.at, turnId: looked.turn }
      const seenAt = look?.turnId == null ? -1 : turns.findIndex((turn) => turn.id === look.turnId)
      // Nothing would be offered but the base: nothing to say.
      if (rounds.length === 0 && seenAt === -1) return none
      // A folder of the person's own, where Althar keeps no turn's files.
      const [local] = yield* sql<{ one: number }>`
        SELECT 1 AS one FROM workspaces WHERE task_id = ${taskId} AND access = 'write' AND coalesce(kind, 'worktree') <> 'worktree' LIMIT 1`
      if (local !== undefined) return { ...none, missing: 'local' } satisfies DiffRanges
      // A worktree gone, or never made from a base: what changed in it can't be read, so no point is whole.
      if (!worktrees.every(canRead)) return { ...none, missing: 'gone' } satisfies DiffRanges
      let missing: Missing | null = null
      const offered = rounds.filter((round) => {
        const kept = keptAt(turns[round.index] as LeadTurn, 'before', worktrees)
        if (typeof kept === 'string') missing ??= kept
        return typeof kept !== 'string'
      })
      let seen: DiffRanges['seen'] = null
      const seenTurn = turns[seenAt]
      if (look !== undefined && seenTurn !== undefined) {
        const kept = keptAt(seenTurn, 'after', worktrees)
        if (typeof kept === 'string') missing ??= kept
        else {
          const since = yield* sinceRefs(worktrees, kept)
          // Offered once something changed since they looked.
          if (since.files.length > 0) seen = { at: look.seenAt, turn: seenTurn.id, ...since }
        }
      }
      // A round answered: its turns, to the next round's, have all ended. A prompt still queued or a turn still running
      // answered nothing yet, whatever changed since the look before it.
      const answeredBy = (at: number) => {
        const next = rounds[at + 1]?.index ?? turns.length
        return turns.slice(rounds[at]?.index ?? turns.length, next).every((turn) => turn.ended)
      }
      const answered =
        seen !== null &&
        rounds.some(
          (round, at) =>
            round.index > seenAt &&
            (round.ask.kind === 'review' || (round.ask.kind === 'person' && round.ask.comments > 0)) &&
            answeredBy(at),
        )
      return {
        seen,
        rounds: offered
          .toReversed()
          .slice(0, ROUNDS_SHOWN)
          .map(({ index: _index, ...round }) => round),
        answered,
        missing,
      } satisfies DiffRanges
    })

  return {
    diffRanges: (taskId: string, looked?: DiffLook | null) => run(onReaders(diffRanges(taskId, looked))),
    changedSince: (taskId: string, from: DiffFrom | undefined) => run(onReaders(changedSince(taskId, from))),
    fileSince: (taskId: string, path: string, from: Exclude<DiffFrom, { kind: 'base' }>) => run(onReaders(fileSince(taskId, path, from))),
  }
}
