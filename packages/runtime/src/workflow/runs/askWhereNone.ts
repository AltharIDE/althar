import { Cause, Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import type { PlanStep } from '../../store/plans/parameters'
import { letRefusalThrough } from '../../store/records/records'
import { summarize } from '../../store/words/words'
import type { RunRow, StuckInfo } from './runRecords'

/**
 * A report, or a Ship, is in the record by the time its run goes on: where what follows couldn't begin, the run would read as
 * going on with nothing under way, and nobody could do anything about it. The person is asked, as of a review that couldn't
 * start. Not where a step is under way: that one goes on, or asks itself.
 */
export const askWhereNone = <E, R, E2, R2>(
  {
    stepsOf,
    stuck,
  }: {
    readonly stepsOf: (run: RunRow) => Effect.Effect<{ readonly review: PlanStep | undefined }, E, R>
    readonly stuck: (run: RunRow, attempt: null, asked: StuckInfo) => Effect.Effect<unknown, E2, R2>
  },
  run: RunRow,
  { round, open }: { readonly round: number; readonly open: number },
  cause: Cause.Cause<unknown>,
) =>
  Effect.gen(function* () {
    if (Cause.hasInterruptsOnly(cause)) return yield* Effect.interrupt
    yield* letRefusalThrough(cause)
    yield* Effect.logWarning('Could not start what follows in a run', cause)
    const sql = yield* SqlClient.SqlClient
    const [left] = yield* sql<{ one: number }>`
        SELECT 1 AS one FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        WHERE n.execution_id = ${run.executionId} AND a.ended_at IS NULL LIMIT 1`
    if (left !== undefined) return
    const { review: reviewer } = yield* stepsOf(run)
    yield* stuck(run, null, {
      step: 'review',
      why: 'failed_to_start',
      detail: summarize(cause) || null,
      agentId: reviewer?.agentId ?? null,
      round,
      open,
    })
  })
