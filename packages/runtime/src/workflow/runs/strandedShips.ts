import type { ActorId, ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { InstanceInfo } from '../../store/instance/instance'
import { moveAttention } from '../../store/records/attentionRequests'
import { WORKSPACE } from '../../store/records/generations'
import { moveAttempt } from '../../store/records/nodeAttempts'
import { change, fact, timestamp } from '../../store/records/records'
import { moveRun } from '../../store/records/runStates'
import { moveTask } from '../../store/records/taskStates'
import { touchCard } from '../../store/threads/cards'
import { addItem } from '../../store/threads/threads'
import { waitingOf } from './runRecords'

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
        // A new Ship's word, or the launch's, on what it read in this transaction: no controller's, so none to be older than.
        under: WORKSPACE,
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

/** What a Ship found under way as Althar starts is owed: nothing, or to end, or to go on, its task open, `kept` here once reviewed. */
type Mend = 'none' | 'end' | 'goOn' | 'goOnKept'

interface LeftStep {
  readonly nodeKey: string
  readonly state: string
  readonly holdReason: string | null
  readonly output: string | null
  readonly sessionId: string | null
}

/**
 * One with no step yet, Althar having stopped between admitting it and its
 * first step, has nothing to carry on: it ends, on an open task too. The rest
 * are put right only on a done task, where an Althar before DEV-362 left
 * them. One at work as Althar stopped goes on as it was asked. One waiting to
 * begin ends: nothing of it is lost, and it may have been asked for long ago.
 * One waiting to go on (after a restart, back from a limit, or its lead to
 * settle what its review found) keeps what it did.
 */
const mendOf = (taskState: string, steps: ReadonlyArray<LeftStep>): Mend => {
  if (steps.length === 0) return 'end'
  if (taskState !== 'done') return 'none'
  const held = steps.find((step) => step.state === 'held' && step.nodeKey !== 'publish')
  if (held === undefined) return 'goOn'
  // Only a step that was let in is carried on after a restart; a hold for a limit says no such thing, but keeps its session.
  const begun =
    steps.length > 1 ||
    held.sessionId !== null ||
    (held.holdReason === 'machine_busy' && waitingOf(held.output, '').place.how === 'restart')
  return begun ? 'goOnKept' : 'end'
}

/**
 * The Ships nothing would carry on, put right as Althar starts, before any
 * step is. What ends sends nothing: its task stays as it is and its commits
 * stay held on the branch, for the person's next Ship. What goes on after a
 * wait of unknown length only finishes its review: nothing goes up that the
 * person asked for too long ago to expect.
 */
export const mendStrandedShips = (instance: InstanceInfo) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const running = yield* sql<{
      id: string
      taskId: string
      projectId: ProjectId
      threadId: string
      parameters: string
      taskState: string
    }>`
      SELECT r.id, r.task_id, r.project_id, t.id AS thread_id, r.parameters, k.state AS task_state
      FROM runs r JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
      JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE r.state = 'running' AND k.state IN ('open', 'done') AND p.archived_at IS NULL`
    for (const run of running) {
      const parameters = JSON.parse(run.parameters) as { ships?: Readonly<Record<string, unknown>> }
      // Only a Ship: a plan's own run may stay under way on a task the person settled, for its lead to be written to again.
      if (parameters.ships === undefined) continue
      const { ships } = parameters
      const notice = (title: string, description: string) =>
        addItem({ projectId: run.projectId, threadId: run.threadId }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title,
          description,
        })
      yield* sql
        .withTransaction(
          Effect.gen(function* () {
            const steps = yield* sql<LeftStep>`
              SELECT n.node_key, a.state, a.hold_reason, a.output, a.provider_session_id AS session_id FROM node_attempts a
              JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
              WHERE e.run_id = ${run.id} ORDER BY a.admitted_at, a.rowid`
            const mend = mendOf(run.taskState, steps)
            if (mend === 'none') return false
            if (mend === 'end') {
              yield* retireRun(run, { stranded: true }, instance.systemId, 'strandedShips.mendStrandedShips')
              yield* notice(
                steps.length === 0
                  ? 'A Ship cut short as Althar stopped has ended. Nothing went up.'
                  : 'A Ship left waiting on this task has ended. Nothing went up.',
                'Anything it was to send is still on the branch. Ship again if it should go up.',
              )
              return true
            }
            // Kept here, as where a task comes to stay here as it ships, and no other change ships after it. One that only
            // reviews sends nothing anyway.
            if (mend === 'goOnKept' && ships['reviewOnly'] !== true) {
              const { next: _next, ...rest } = ships
              yield* change('runs', run.id, { parameters: JSON.stringify({ ...parameters, ships: { ...rest, stays: true } }) })
              yield* notice(
                'A Ship left waiting on this task finishes its review now. Nothing goes up.',
                'What it was to send stays on the branch. Ship again if it should go up.',
              )
            }
            yield* reopenedToShip({ id: run.taskId, projectId: run.projectId }, instance.systemId, 'strandedShips.mendStrandedShips')
            return true
          }),
        )
        .pipe(
          Effect.flatMap((mended) => (mended ? touchCard(run.taskId) : Effect.void)),
          // One that can't be put right is left as it is, and the rest go on.
          Effect.catchCause((cause) => Effect.logWarning('Could not put right a Ship nothing would carry on', cause)),
        )
    }
  })
