import type { ActorId, ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { InstanceInfo } from '../../store/instance/instance'
import { moveAttention } from '../../store/records/attentionRequests'
import { moveAttempt } from '../../store/records/nodeAttempts'
import { change, fact, timestamp } from '../../store/records/records'
import { moveRun } from '../../store/records/runStates'
import { moveTask } from '../../store/records/taskStates'
import { touchCard } from '../../store/threads/cards'
import { addItem } from '../../store/threads/threads'

/*
 * A Ship's run and its task's state, held together: a task is open while a
 * Ship of it is under way, as what waits for a place, a reset or the
 * connection is only looked at on a task that isn't settled. An Althar before
 * DEV-362 left a merged task done as its Ship began, so a review of it that
 * had to wait was never started, nor ended.
 */

/** A merged task whose new work ships is open again, until that merges too; inside a transaction of its own or its caller's. */
export const reopenedToShip = (task: { readonly id: string; readonly projectId: ProjectId }, actorId: ActorId, by: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const [now] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.id}`
        if (now?.state !== 'done') return
        const revision = yield* moveTask(task.id, { to: 'open', set: { settledAt: null }, by })
        yield* fact({
          projectId: task.projectId,
          aggregateType: 'task',
          aggregateId: task.id,
          revision,
          type: 'task.reopened',
          payload: { shipped: true },
          actorId,
        })
      }),
    )
  })

/** Ends a run that goes no further, with its steps not over and what they asked the person, inside the caller's transaction. */
export const retireRun = (
  run: { readonly id: string; readonly taskId: string; readonly projectId: ProjectId },
  why: Readonly<Record<string, unknown>>,
  actorId: ActorId,
  by: string,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const at = yield* timestamp
    const attempts = yield* sql<{ id: string; nodeId: string; output: string | null }>`
      SELECT a.id, a.node_id, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ${run.id}
        AND a.state NOT IN ('succeeded', 'failed', 'cancelled', 'superseded')`
    for (const attempt of attempts) {
      const revision = yield* moveAttempt(attempt.id, {
        to: 'cancelled',
        set: {
          holdReason: null,
          output: JSON.stringify({ ...(JSON.parse(attempt.output ?? '{}') as object), stopped: true, ...why }),
          endedAt: at,
        },
        by,
      })
      yield* change('nodes', attempt.nodeId, { state: 'cancelled' })
      yield* fact({
        projectId: run.projectId,
        aggregateType: 'node_attempt',
        aggregateId: attempt.id,
        revision,
        type: 'node_attempt.cancelled',
        payload: { stopped: true, ...why },
        actorId,
      })
    }
    const calls = yield* sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${run.taskId}
      AND state = 'open' AND node_attempt_id IN (SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id WHERE e.run_id = ${run.id})`
    for (const call of calls) {
      const revision = yield* moveAttention(call.id, { to: 'withdrawn', by })
      yield* fact({
        projectId: run.projectId,
        aggregateType: 'attention_request',
        aggregateId: call.id,
        revision,
        type: 'attention_request.withdrawn',
        payload: why,
        actorId,
      })
    }
    const active = yield* sql<{ id: string }>`SELECT id FROM run_attempts WHERE run_id = ${run.id} AND state = 'active'`
    for (const attempt of active) yield* change('run_attempts', attempt.id, { state: 'interrupted', endedAt: at })
    const executions = yield* sql<{ id: string }>`SELECT id FROM workflow_executions WHERE run_id = ${run.id}`
    for (const execution of executions) yield* change('workflow_executions', execution.id, { state: 'cancelled', endedAt: at })
    const revision = yield* moveRun(run.id, { to: 'cancelled', set: { endedAt: at }, by })
    yield* fact({
      projectId: run.projectId,
      aggregateType: 'run',
      aggregateId: run.id,
      revision,
      type: 'run.cancelled',
      payload: why,
      actorId,
    })
  })

/**
 * The Ships an Althar before DEV-362 left under way on a done task, put right
 * as this one starts, before anything carries on. One whose step waits, for
 * however long, ends: the person asked for it too long ago for it to go up
 * unasked now. Its task stays done and its commits stay held on the branch,
 * for the person's next Ship. One at work as Althar stopped goes on, its task
 * open for it.
 */
export const mendStrandedShips = (instance: InstanceInfo) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const left = yield* sql<{ id: string; taskId: string; projectId: ProjectId; threadId: string; parameters: string; waits: number }>`
      SELECT r.id, r.task_id, r.project_id, t.id AS thread_id, r.parameters,
        EXISTS (SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
          WHERE e.run_id = r.id AND a.state = 'held' AND n.node_key <> 'publish') AS waits
      FROM runs r JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
      JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE r.state = 'running' AND k.state = 'done' AND p.archived_at IS NULL`
    // Only a Ship: a plan's own run may stay under way on a task the person settled, for its lead to be written to again.
    for (const run of left.filter((one) => (JSON.parse(one.parameters) as { ships?: unknown }).ships !== undefined))
      yield* sql
        .withTransaction(
          Effect.gen(function* () {
            if (run.waits === 0)
              return yield* reopenedToShip(
                { id: run.taskId, projectId: run.projectId },
                instance.systemId,
                'strandedShips.mendStrandedShips',
              )
            yield* retireRun(run, { stranded: true }, instance.systemId, 'strandedShips.mendStrandedShips')
            yield* addItem({ projectId: run.projectId, threadId: run.threadId }, 'notice', {
              source: 'runtime',
              severity: 'info',
              title: 'A Ship left waiting on this task has ended. Nothing went up.',
              description: 'Anything it was to send is still on the branch. Ship again if it should go up.',
            })
          }),
        )
        .pipe(
          Effect.andThen(touchCard(run.taskId)),
          // One that can't be put right is left as it is, and the rest go on.
          Effect.catchCause((cause) => Effect.logWarning('Could not put right a Ship left on a done task', cause)),
        )
  })
