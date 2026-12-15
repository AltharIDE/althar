import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { WorkerOwned } from '../../store/plans/workerExecution'

/** The worker a plan's parameters place its task on: none where they name none, or can't be read. */
const placementOf = (parameters: string): string | undefined => {
  try {
    const { workerId } = JSON.parse(parameters) as { readonly workerId?: unknown }
    return typeof workerId === 'string' ? workerId : undefined
  } catch {
    return undefined
  }
}

/**
 * The task folders a worker keeps for this home (ADR-103): each task whose last accepted plan places it on the worker and
 * that hasn't settled, by its project and each of its workspaces, which a task's folder there is named by. The projects
 * named are all of the home's: a worker lets go each other task folder of them it keeps, its work being where its task is
 * now, or the task settled. A task whose plan places it elsewhere, or nowhere, owns no folder there.
 */
export const ownedOf = (workerId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const projects = yield* sql<{ id: string }>`SELECT id FROM projects`
    // Each task at work's accepted plans, its latest first: where that places it is where the task works.
    const plans = yield* sql<{ taskId: string; projectId: string; parameters: string }>`
      SELECT p.task_id, t.project_id, p.parameters
      FROM task_plans p JOIN tasks t ON t.id = p.task_id
      WHERE p.state = 'accepted' AND t.state IN ('draft', 'open')
      ORDER BY p.task_id, p.decided_at DESC, p.rowid DESC`
    const latest = new Map<string, (typeof plans)[number]>()
    for (const plan of plans) if (!latest.has(plan.taskId)) latest.set(plan.taskId, plan)
    const placed = [...latest.values()].filter((plan) => placementOf(plan.parameters) === workerId)
    const projectOf = new Map(placed.map((plan) => [plan.taskId, plan.projectId]))
    const workspaces =
      placed.length === 0
        ? []
        : yield* sql<{ id: string; taskId: string }>`
          SELECT id, task_id FROM workspaces WHERE access = 'write' AND task_id IN ${sql.in([...projectOf.keys()])}`
    return {
      projectIds: projects.map((project) => project.id),
      folders: workspaces.flatMap(({ id, taskId }) => {
        const projectId = projectOf.get(taskId)
        return projectId === undefined ? [] : [{ projectId, workspaceId: id }]
      }),
    } satisfies WorkerOwned
  })
