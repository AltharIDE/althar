import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { ModelUnchanged } from '../kit/errors/errors'
import type { WorkerExecutionPlatform } from '../store/plans/workerExecution'
import { workerChoiceFor } from '../workspace/workers/workerOpening'
import { leadReviews } from '../connections/codeHosts/reviewing'
import { MERGE_REVIEW } from '../workspace/worktrees/reviewCopy'

/*
 * Where a thread's session starts: its project, the lead a review on it reviews, whether its agent only reads, and what the task's worker can start.
 */

export const makeThreadPlace = (dependencies: {
  readonly workers: WorkerExecutionPlatform | undefined
  readonly deviceId: string
  /** The id of the live session on a thread. */
  readonly liveSession: (threadId: string) => string | undefined
}) => {
  /**
   * The task's lead as it leads now: its live session; else the last that took the thread over, not a start or a switch
   * that failed or is still under way, which left the lead before it where it was.
   */
  const leadOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [task] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
      if (task === undefined) return undefined
      const live = dependencies.liveSession(task.id)
      const [lead] =
        live !== undefined
          ? yield* sql<{ agentId: string; model: string | null }>`
              SELECT agent_id, model FROM provider_sessions WHERE id = ${live}`
          : yield* sql<{ agentId: string; model: string | null }>`
              SELECT agent_id, model FROM provider_sessions WHERE thread_id = ${task.id} AND state NOT IN ('failed', 'starting')
              ORDER BY started_at DESC, rowid DESC LIMIT 1`
      return lead
    })

  /**
   * A thread's project, and on a review's thread the lead it reviews, as it leads now on the task's thread; and whether it goes
   * only to an agent that can review, as such a thread does and the lead of someone else's pull request's review.
   */
  const placeOf = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ projectId: string; kind: string; nodeKey: string | null; taskId: string | null }>`
        SELECT project_id, kind, node_key, task_id FROM threads WHERE id = ${threadId}`
      if (thread === undefined) return undefined
      // A review after merge too, on a thread of its own (workflow/reviews/mergeReviews.ts): never on the lead's agent and model either.
      const review = thread.kind === 'step' && (thread.nodeKey === 'review' || thread.nodeKey === MERGE_REVIEW)
      const lead = review && thread.taskId !== null ? yield* leadOf(thread.taskId) : undefined
      const reads =
        review || (thread.kind === 'task' && thread.taskId !== null && (yield* leadReviews(thread.taskId, dependencies.deviceId)))
      return { projectId: thread.projectId, lead, reads }
    })

  /** What the worker a task runs on can start its lead on; none where it runs on this computer. */
  const leadWorker = (threadId: string) =>
    Effect.gen(function* () {
      if (dependencies.workers === undefined) return undefined
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ taskId: string; projectId: string }>`
        SELECT task_id, project_id FROM threads WHERE id = ${threadId} AND kind = 'task'`
      return thread === undefined ? undefined : yield* workerChoiceFor(dependencies.workers, thread.projectId, thread.taskId)
    })

  /** Refuses a lead picked for a thread that its worker can't start. */
  const checkLeadPick = (threadId: string, agentId: string, model: string | undefined) =>
    Effect.gen(function* () {
      const worker = yield* leadWorker(threadId)
      const summary = worker?.refuses({ agentId, model: model ?? null })
      if (summary !== undefined) return yield* new ModelUnchanged({ agentId, model: model ?? '', summary })
    })

  return { placeOf, leadWorker, checkLeadPick }
}
