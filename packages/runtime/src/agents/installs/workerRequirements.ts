import type { WorkerPlanRequirements } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

/** Whether a plan runs only on this workspace: as it says, else as its `here` does (workflow/runs/runRecords.ts, `PlanParameters.workspaceOnly`). */
export const workspaceOnlyOf = (parameters: { readonly here?: boolean | undefined; readonly workspaceOnly?: boolean | undefined }) =>
  parameters.workspaceOnly ?? parameters.here === true

export const workerRequirementsOf = (taskId: string, flags: Pick<WorkerPlanRequirements, 'workspaceOnly' | 'readOnly'>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ repositoryCount: number }>`
      SELECT count(*) AS repository_count FROM task_repository_requirements WHERE task_id = ${taskId}`
    return { ...flags, repositoryCount: row?.repositoryCount ?? 0 }
  })

export const workerRequirementFields = (taskId: string, workspaceOnly: boolean, readOnly: boolean) =>
  Effect.map(workerRequirementsOf(taskId, { workspaceOnly, readOnly }), (workerRequirements) => ({ workerRequirements }))
