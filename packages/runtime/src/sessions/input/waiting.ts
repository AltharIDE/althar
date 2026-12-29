import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ProjectId } from '@althar/domain'

import { Instance } from '../../store/instance/instance'
import { change, fact } from '../../store/records/records'

/*
 * What waits in a thread's line, as the record says it: what the person
 * stopped, what they said after, and what a turn may have given its agent
 * already. A launch reads all of it here, so what was held in one is held in
 * the next.
 */

const factsOf = (input: string) => `record_events fi WHERE fi.aggregate_type = 'user_input' AND fi.aggregate_id = ${input}.id`

/**
 * When the input `input` (a table alias) was last said, as SQL: accepted, or let go or put back in line since by the person, as
 * their Try again does. The record's place, to hold against another's.
 */
export const saidIn = (input: string) =>
  `(SELECT coalesce(max(fi.sequence), 0) FROM ${factsOf(input)}
    AND (fi.type IN ('user_input.accepted', 'user_input.interrupt_requested', 'user_input.released')
      OR (fi.type = 'user_input.requeued' AND fi.actor_id IN (SELECT pa.id FROM actors pa WHERE pa.kind = 'person'))))`

/**
 * Whether the thread was stopped as `input` (a table alias) waited, as SQL, and after `since`, a place in the record: no launch
 * starts an agent on it, until it is said again. Whoever starts one gives it all the same.
 */
export const stoppedIn = (input: string, since = '0') =>
  `(SELECT coalesce(max(fi.sequence), 0) FROM ${factsOf(input)} AND fi.type = 'user_input.stopped') > max(${saidIn(input)}, ${since})`

/**
 * Whether `input` (a table alias) is for an agent to start on, as SQL: the person's word, from their window or a paired device,
 * or what a coordinator was told that starts one (`wakes`), as their answer to its question.
 */
export const startsIn = (input: string) =>
  `((${input}.sender_kind IN ('window', 'paired_device') AND ${input}.author_actor_id IN (SELECT pa.id FROM actors pa WHERE pa.kind = 'person'))
    OR EXISTS (SELECT 1 FROM ${factsOf(input)} AND fi.type IN ('user_input.accepted', 'user_input.interrupt_requested')
      AND json_extract(fi.payload, '$.wakes') = 1))`

/**
 * Whether a turn went out with `input` (a table alias) that may have given it to its agent, as SQL: it is never sent again by
 * itself. Not where the agent refused it, or had lost its session, nor where the person had it put back in line since.
 */
export const givenIn = (input: string) =>
  `EXISTS (SELECT 1 FROM turn_delivery_inputs gi JOIN turn_deliveries gd ON gd.id = gi.delivery_id
    WHERE gi.user_input_id = ${input}.id AND gd.delivered_at IS NOT NULL
      AND coalesce(gd.error_class, '') NOT IN ('turn_in_progress', 'session_lost')
      AND (SELECT coalesce(max(gf.sequence), 9223372036854775807) FROM record_events gf WHERE gf.aggregate_type = 'turn_delivery' AND gf.aggregate_id = gd.id)
        > ${saidIn(input)})`

/** Whether a message waits for a launch to start an agent on it: still in line, neither held, stopped, nor given to one already. */
export const waitsForAgent = (inputId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const waiting = yield* sql`
      SELECT 1 FROM user_inputs i WHERE i.id = ${inputId} AND i.state = 'queued' AND i.held_for_person = 0
        AND NOT ${sql.unsafe(givenIn('i'))} AND NOT ${sql.unsafe(stoppedIn('i'))}`
    return waiting.length > 0
  })

/** Keeps that a thread was stopped, on what waits in it: no launch starts an agent on that (`stoppedIn`). */
export const keepStopped = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { systemId } = yield* Instance
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const waiting = yield* sql<{ id: string; projectId: ProjectId }>`
          SELECT id, project_id FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued' AND held_for_person = 0`
        for (const one of waiting)
          yield* fact({
            projectId: one.projectId,
            aggregateType: 'user_input',
            aggregateId: one.id,
            revision: yield* change('user_inputs', one.id, { heldForPerson: 0 }),
            type: 'user_input.stopped',
            actorId: systemId,
          })
      }),
    )
  }).pipe(
    Effect.catchCause((cause) => Effect.logError('Could not keep that a thread was stopped', cause)),
    Effect.uninterruptible,
  )
