import type { ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { UNREAD } from '../store/threads/threads'
import { COMPACT } from './briefs/compact'
import type { Running } from './state'

/* What Try again reads of a thread (`Sessions.tryAgain`): how its last turn or start ended, and whose words it would say again. */

/**
 * Whether what a turn (`d`) was asked is no longer its own to go on with: all of it went back to the queue, which asks for
 * itself, or was taken back from there. False for one whose request came with its brief, with nothing said in it.
 */
export const wentBack = (sql: SqlClient.SqlClient) => sql`(
  EXISTS (SELECT 1 FROM turn_delivery_inputs di WHERE di.delivery_id = d.id)
  AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN user_inputs u ON u.id = di.user_input_id
    WHERE di.delivery_id = d.id AND u.state NOT IN ${sql.in(UNREAD)}))`

/**
 * Whether the person interrupted a turn (`d`), so nothing is left of it to go on with: one cut short any other way, by Althar or
 * its session going, is. Kept with the turn's end; an earlier release kept only the thread's line of it.
 */
const stoppedByPerson = (sql: SqlClient.SqlClient) => sql`(d.state = 'interrupted' AND (
  EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'turn_delivery' AND e.aggregate_id = d.id
    AND e.type = 'turn_delivery.interrupted' AND e.payload ->> '$.stoppedBy' = 'person')
  OR EXISTS (SELECT 1 FROM thread_items i WHERE i.delivery_id = d.id AND i.kind = 'notice' AND i.content ->> '$.role' = 'interrupted')))`

/**
 * What the thread's last start that failed was started on, as its notice says (sessionConnections.ts, `unstarted`), and whether
 * that is still the last that happened there (`stands`): no other session started since, and no turn was asked for.
 */
export const failedStartOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [said] = yield* sql<{ started: string; stands: number }>`
      SELECT json_extract(i.content, '$.startFailed') AS started,
        NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = i.thread_id AND s.started_at > i.created_at)
        AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = i.thread_id AND d.requested_at > i.created_at) AS stands
      FROM thread_items i
      WHERE i.thread_id = ${threadId} AND i.kind = 'notice' AND json_extract(i.content, '$.startFailed') IS NOT NULL
      ORDER BY i.sequence DESC LIMIT 1`
    if (said === undefined) return undefined
    const started = JSON.parse(said.started) as { agentId?: unknown; model?: unknown; effort?: unknown }
    if (typeof started.agentId !== 'string') return undefined
    return {
      agentId: started.agentId,
      stands: said.stands === 1,
      ...(typeof started.model === 'string' ? { model: started.model } : {}),
      ...(typeof started.effort === 'string' ? { effort: started.effort } : {}),
    }
  })

/** The thread's last turn the person hasn't undone, whether it only compacted the agent's context, whether what it was asked went back (`wentBack`), whether it was a goal's own round, whether the person interrupted it, and whether Try again has anything to go on: a turn that failed, a session gone, or a start that failed. */
export const retryOf = (threads: ReadonlyMap<string, Running>, threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{
      id: string
      state: string
      projectId: ProjectId
      compacting: number
      back: number
      goalRound: number
      stopped: number
    }>`
      SELECT d.id, d.state, t.project_id, d.prompt IS ${COMPACT} AS compacting, d.goal_round, ${wentBack(sql)} AS back, ${stoppedByPerson(sql)} AS stopped
      FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
      WHERE d.thread_id = ${threadId} AND d.undone_at IS NULL ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1`
    const [session] = yield* sql<{ id: string; state: string; agentId: string }>`
      SELECT id, state, agent_id FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
    const running = threads.get(threadId)
    // No session ever recorded, as where its first start failed before one was: that start is tried again.
    if (session === undefined) {
      const started = yield* failedStartOf(threadId)
      return { last, retryable: started !== undefined && running === undefined, started, agentId: started?.agentId ?? '' }
    }
    const ready =
      session.state !== 'starting' &&
      !running?.stopping &&
      !running?.turnRunning &&
      last?.state !== 'pending' &&
      last?.state !== 'delivered'
    const retryable = ready && (last?.state === 'failed' || running === undefined || running.deliveryHeld === 'recovery')
    return { last, retryable, agentId: session.agentId }
  })

/**
 * Whether what Try again would go on from failed: its last turn, its last start, or a connection lost before a turn. A session
 * that is only over, as where the person stopped it or its work was done, is theirs alone to try again.
 */
export const failedOf = (threads: ReadonlyMap<string, Running>, threadId: string) =>
  Effect.gen(function* () {
    const { last, retryable } = yield* retryOf(threads, threadId)
    if (!retryable) return false
    if (last?.state === 'failed' || threads.get(threadId)?.deliveryHeld === 'recovery') return true
    return (yield* failedStartOf(threadId))?.stands === true
  })

/** Whether its last turn failed with nothing the person said in it or waiting (`Sessions.retriesNothingOfTheirs`). */
export const retriesNothingOfTheirs = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ id: string; state: string }>`
      SELECT id, state FROM turn_deliveries WHERE thread_id = ${threadId} AND undone_at IS NULL ORDER BY requested_at DESC, rowid DESC LIMIT 1`
    if (last?.state !== 'failed') return false
    // What the person said, from their window or a paired device: in the turn that failed, or waiting, held or queued.
    const [theirs] = yield* sql<{ id: string }>`
      SELECT i.id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
      WHERE i.thread_id = ${threadId} AND a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device')
        AND (i.state = 'queued' OR i.id IN (SELECT user_input_id FROM turn_delivery_inputs WHERE delivery_id = ${last.id}))
      LIMIT 1`
    return theirs === undefined
  })
