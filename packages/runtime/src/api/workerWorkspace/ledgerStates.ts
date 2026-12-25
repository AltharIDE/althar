import type { DatabaseSync, StatementSync } from 'node:sqlite'

import { canTransition, type Lifecycle } from '@althar/domain'

/*
 * The worker ledger's states, a diagnostic's or a project command's attempt and an agent's run on a worker, are drawn
 * and written here and nowhere else (docs/plans/refactor.md, 2.3). The ledger is a file of its own, on node:sqlite,
 * apart from the store: its states are no words of the store's, so their lifecycles are drawn here, in the shape of
 * `@althar/domain`'s, rather than there, where each would want a table of its words in the store. Its statements are
 * prepared once as it opens: each moves a row only from the states it names, fenced as its caller says, to the one it
 * gives, in one statement, so of two moves from one state one is made, as `move` does in the store. As each
 * statement's edges are known as it is prepared, they are checked then, not as a row moves: one its lifecycle doesn't
 * draw fails the ledger's opening, in a test or not, so every test that opens a ledger refuses it before any row moves,
 * and a release can't take it. A row is made in a state its lifecycle starts in, checked so too.
 */

/**
 * Where a diagnostic or a project's command, given to an execution worker, stands: queued for it, offered to it,
 * claimed by it on a lease, then succeeded, failed, cancelled, or unknown, where the workspace can't tell how it went.
 */
export type WorkerAttemptState = 'queued' | 'offered' | 'claimed' | 'succeeded' | 'failed' | 'cancelled' | 'unknown'

/** Where an agent's run on an execution worker stands: active, or ended as its worker said. */
export type WorkerRunState = 'active' | 'exited' | 'stopped' | 'start_failed'

/**
 * A diagnostic or a project's command is queued for its worker, offered as it asks for work, and claimed on a lease,
 * each move fenced. Claimed, it ends as its worker says: succeeded, failed, cancelled where the person asked, or
 * unknown. One queued or offered is cancelled at once; one its worker was removed under, or offered and said unknown,
 * ends unknown.
 */
export const workerAttemptLifecycle: Lifecycle<WorkerAttemptState> = {
  name: 'worker attempt',
  starts: ['queued'],
  edges: {
    queued: ['offered', 'cancelled', 'unknown'],
    offered: ['claimed', 'cancelled', 'unknown'],
    claimed: ['succeeded', 'failed', 'cancelled', 'unknown'],
    succeeded: [],
    failed: [],
    cancelled: [],
    unknown: [],
  },
}

/** An agent's run on a worker is active until its worker says it exited, was stopped, or never started. */
export const workerRunLifecycle: Lifecycle<WorkerRunState> = {
  name: 'worker run',
  starts: ['active'],
  edges: {
    active: ['exited', 'stopped', 'start_failed'],
    exited: [],
    stopped: [],
    start_failed: [],
  },
}

/** A lifecycle's name, with its article, to begin a sentence. */
const an = (lifecycle: Lifecycle<string>) => `${/^[aeiou]/.test(lifecycle.name) ? 'An' : 'A'} ${lifecycle.name}`

/** A move of a ledger row's state along its lifecycle (`moving`). */
export interface LedgerMove<S extends string> {
  /** Where it may move from: a row that stands anywhere else is left as it is, and the statement changes nothing. */
  readonly from: ReadonlyArray<S>
  readonly to: S
  /** What else changes with its state, as SQL: its values come first, before `where`'s. */
  readonly set?: string
  /** Which row, as SQL, with the fence it moves under. */
  readonly where: string
  /** What the statement returns of the row it moved. */
  readonly returning?: string
  /** Whose move it is, said where its lifecycle doesn't draw it: the ledger's call that makes it, as `next`. */
  readonly by: string
}

/** A statement that moves a ledger row's state as `move` says, its edges checked against `lifecycle` as it is prepared. */
export const moving = <S extends string>(db: DatabaseSync, lifecycle: Lifecycle<S>, table: string, move: LedgerMove<S>): StatementSync => {
  for (const from of move.from)
    if (from !== move.to && !canTransition(lifecycle, from, move.to))
      throw new Error(`${an(lifecycle)} may not move from ${from} to ${move.to}, which its lifecycle doesn't draw: by ${move.by}`)
  const set = move.set === undefined ? '' : `, ${move.set}`
  const from = move.from.map((state) => `'${state}'`).join(', ')
  const returning = move.returning === undefined ? '' : ` RETURNING ${move.returning}`
  return db.prepare(`UPDATE ${table} SET state = '${move.to}'${set} WHERE (${move.where}) AND state IN (${from})${returning}`)
}

/** A state a row is made in, as SQL, checked as its statement is written to be one its lifecycle starts in. */
export const madeIn = <S extends string>(lifecycle: Lifecycle<S>, state: S, by: string): string => {
  if (!lifecycle.starts.includes(state))
    throw new Error(`${an(lifecycle)} may not be made ${state}, where its lifecycle doesn't start: by ${by}`)
  return `'${state}'`
}
