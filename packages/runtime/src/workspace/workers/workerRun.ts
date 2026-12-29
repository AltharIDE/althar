import { workerAgentUnfit, workerName, workerNameOf } from '@althar/contracts'
import { AgentStartFailed } from '@althar/provider-adapters'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Setups } from '../launches/setups'
import type { WorkerExecutionPlatform, WorkerOpening } from '../../store/plans/workerExecution'
import { workerOpeningOf, workerRefusal, type TaskRepository } from './workerOpening'

/** The worker as the person named it, connected or not. */
export const workerCalled = (platform: WorkerExecutionPlatform | undefined, projectId: string, workerId: string) => {
  const listed = platform?.list(projectId).find((one) => one.workerId === workerId)
  if (listed !== undefined) return workerName(listed)
  const enrolled = platform?.enrolled?.()?.find((one) => one.workerId === workerId)
  return enrolled?.name ?? workerNameOf(workerId)
}

/**
 * Why a command the person runs in a task can't start on its worker now, where something real keeps it: the worker isn't
 * connected, or, on an older release that works on one task at a time, it works on another. None where it can take it.
 */
export const workerRunRefusal = (input: {
  readonly platform: WorkerExecutionPlatform | undefined
  readonly projectId: string
  readonly taskId: string
  readonly workerId: string
  readonly worktree: string
}) =>
  Effect.gen(function* () {
    const { platform, projectId, workerId } = input
    const name = workerCalled(platform, projectId, workerId)
    // Its folder there open, or kept while its stream comes back: it runs there, once the worker is back if it is between streams.
    if (platform?.holds?.({ workerId, projectId, worktree: input.worktree }) === true) return undefined
    if (platform?.list(projectId).some((one) => one.workerId === workerId) !== true)
      return `${name} isn’t connected. Start it again, or run this once it’s back.`
    const enrolled = platform.enrolled?.()?.find((one) => one.workerId === workerId)
    const listed = platform.list(projectId).find((one) => one.workerId === workerId)
    if (listed?.sideBySide === true)
      return listed.busy ? `${name} is updating. Run this once it’s back on its new release, in a moment.` : undefined
    if (enrolled?.busy !== true && listed?.busy !== true) return undefined
    const sql = yield* SqlClient.SqlClient
    const [holder] =
      enrolled?.folderId === undefined
        ? []
        : yield* sql<{ taskId: string; title: string }>`
            SELECT t.id AS task_id, t.title FROM folders w JOIN tasks t ON t.id = w.task_id WHERE w.id = ${enrolled.folderId}`
    if (holder?.taskId === input.taskId) return `${name} is still stopping this task’s last run there. Run it again in a moment.`
    // Its release runs one task at a time: a newer one runs them side by side.
    return holder === undefined
      ? `${name} is working on another task, and its release runs one task at a time. Update it to run tasks side by side, or run this once that’s done.`
      : `${name} is working on “${holder.title}”, and its release runs one task at a time. Update it to run tasks side by side, or run this once that’s done.`
  })

/**
 * How a task's folder opens on its worker for a command the person runs while nothing of the task is open there: as its
 * lead's start opens it, its setup and all, beside the agent its lead last ran on, or another ready there.
 */
export const workerRunOpening = (input: {
  readonly setups: Setups['Service']
  readonly platform: WorkerExecutionPlatform | undefined
  readonly projectId: string
  readonly taskId: string
  readonly workerId: string
  readonly toolPort: number
  readonly deviceId: string
}): Effect.Effect<WorkerOpening, AgentStartFailed, SqlClient.SqlClient> =>
  Effect.gen(function* () {
    const { platform, projectId, taskId, workerId } = input
    const failed = (reason: string) => new AgentStartFailed({ command: 'run', reason })
    const sql = yield* SqlClient.SqlClient
    const name = workerCalled(platform, projectId, workerId)
    const worker = platform?.list(projectId).find((one) => one.workerId === workerId)
    if (worker === undefined) return yield* failed(`${name} isn’t connected. Start it again, or run this once it’s back.`)
    const repositories = yield* sql<TaskRepository>`
      SELECT b.display_name AS name, w.path AS worktree, b.folder AS within
      FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ${taskId} AND w.device_id = ${input.deviceId} AND w.state = 'ready' AND w.access = 'write'
      ORDER BY b.created_at, b.rowid`.pipe(Effect.orDie)
    const [first] = repositories
    if (first === undefined) return yield* failed('The task has no worktree here to send to its worker.')
    // The agent its folder opens beside, never spoken to: its lead's, where that is ready there, else any that is.
    const [lead] = yield* sql<{ agentId: string }>`
      SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
      WHERE t.task_id = ${taskId} AND t.kind = 'task' ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1`.pipe(Effect.orDie)
    const ready = worker.providers.filter((providerId) => workerAgentUnfit(worker, providerId) === undefined)
    // A worker that opens a task's folder with no agent of its own needs none ready to run a command there.
    const providerId =
      lead !== undefined && (ready.includes(lead.agentId) || worker.sideBySide === true)
        ? lead.agentId
        : (ready[0] ?? (worker.sideBySide === true ? worker.providers[0] : undefined))
    // None ready there: what its own check found, as a lead's start would say it.
    if (providerId === undefined)
      return yield* failed(
        workerRefusal(worker, workerId, lead?.agentId ?? worker.providers[0] ?? '') ?? `${name} has no agent ready there.`,
      )
    const opening = yield* workerOpeningOf({
      setups: input.setups,
      taskId,
      worktree: first.worktree,
      repositories,
      readiness: worker.readiness,
      worker: name,
    }).pipe(Effect.mapError(failed))
    return {
      folderId: opening.folderId,
      worktree: first.worktree,
      providerId,
      toolPort: input.toolPort,
      ...(opening.setup === undefined ? {} : { setup: opening.setup }),
      ...(opening.teardown === undefined ? {} : { teardown: opening.teardown }),
      ...(opening.repositories === undefined ? {} : { repositories: opening.repositories }),
      begins: opening.begins,
      record: (opened) => opening.record(opened).pipe(Effect.provideService(SqlClient.SqlClient, sql)),
      unfinished: opening.unfinished,
    }
  })
