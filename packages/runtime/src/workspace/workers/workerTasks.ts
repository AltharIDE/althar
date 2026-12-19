import type { WorkerTask } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { placedOn } from '../../store/plans/placedOn'

/*
 * The home's tasks on one of its workers (ADR-103), as removing it finds them: each not ended whose plan places it there.
 * `placed`, its accepted plan runs there (`workerId`), begun or still waiting for room there; `planned`, its plan is
 * chosen to run there (`runsOn`) and hasn't begun, as one counting down or held. Removing the worker moves each home
 * (api/workers.ts, workflow/runs/workerRemoval.ts), and Remove names them first (`GetWorkerTasks`).
 */

/** A task on a worker, with what moving it home needs: its plan, and its project. */
export interface TaskOnWorker extends WorkerTask {
  readonly on: 'planned' | 'placed'
  readonly planId: string
  readonly projectId: ProjectId
  /** Its plan's state: a proposed plan is placed by its card's Runs on, an accepted one by a move. */
  readonly planState: 'proposed' | 'accepted'
}

/** The tasks on a worker, placed ones first, each once, in the order they were planned. */
export const tasksOnWorker = (workerId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // Every plan not decided against of a task not ended: few, and where each runs is inside its parameters.
    const plans = yield* sql<{
      planId: string
      planState: 'proposed' | 'accepted'
      parameters: string
      taskId: string
      threadId: string
      title: string
      projectId: ProjectId
      project: string
    }>`
      SELECT tp.id AS plan_id, tp.state AS plan_state, tp.parameters, t.id AS task_id, th.id AS thread_id, t.title,
        t.project_id, p.name AS project
      FROM task_plans tp JOIN tasks t ON t.id = tp.task_id JOIN projects p ON p.id = t.project_id
      JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
      WHERE tp.state IN ('proposed', 'accepted') AND t.state IN ('draft', 'open')
      ORDER BY tp.proposed_at, tp.rowid`
    const found = new Map<string, TaskOnWorker>()
    for (const { parameters, ...plan } of plans) {
      let read: unknown
      try {
        read = JSON.parse(parameters)
      } catch {
        continue
      }
      const placed = plan.planState === 'accepted' && (read as { readonly workerId?: unknown } | null)?.workerId === workerId
      const planned = !placed && placedOn(read).runsOn === workerId
      if (!placed && !planned) continue
      // Placed there is what it is, whatever another plan of it says.
      if (found.get(plan.taskId)?.on === 'placed') continue
      found.set(plan.taskId, { ...plan, on: placed ? 'placed' : 'planned' })
    }
    return [...found.values()].sort((one, other) => (one.on === other.on ? 0 : one.on === 'placed' ? -1 : 1))
  })
