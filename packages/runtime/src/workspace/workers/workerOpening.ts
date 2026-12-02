import { basename, dirname, join } from 'node:path'

import { type ProjectWorker, type WorkerReadiness, type WorkerUnfit, workerName, workerNameOf, workerUnfitWords } from '@althar/contracts'
import { WORKER_REPOSITORY_FOLDER, type WorkerSetup } from '@althar/worker-protocol/agent-runs'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Setups } from '../launches/setups'
import { needsAcross, needsOn, toolsToInstall } from '../launches/toolNeeds'
import type { AssignedRepository, WorkerExecution } from '../../store/plans/workerExecution'

/** A repository of a task, as its folder on the home has it. */
export interface TaskRepository {
  readonly name: string
  readonly worktree: string
  readonly within: string | null
}

/**
 * How a task's folder opens on its worker, as its lead's start and a command the person runs both open it: its workspace,
 * its repositories where it has several, the setup each runs there with the tools the worker installs first, and what
 * keeps each setup's outcome. Fails with words to show, where it can't open there.
 */
export const workerOpeningOf = (input: {
  readonly setups: Setups['Service']
  readonly taskId: string
  /** The task's own folder: the first repository's where it has several. */
  readonly worktree: string
  readonly repositories: ReadonlyArray<TaskRepository>
  readonly readiness: WorkerReadiness | undefined
  readonly worker: string
}) =>
  Effect.gen(function* () {
    const { setups, taskId, worktree, repositories: all, worker } = input
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      id: string
      path: string
    }>`SELECT id, path FROM workspaces WHERE task_id = ${taskId} AND access = 'write'`.pipe(Effect.orDie)
    const workspace = rows.find((row) => row.path === worktree)
    if (workspace === undefined) return yield* Effect.fail(`Its folder on ${worker} isn’t ready yet.`)
    const grouped = all.length > 1
    const root = grouped ? dirname(worktree) : worktree
    const repositories: AssignedRepository[] = []
    if (grouped) {
      for (const repository of all) {
        const bound = rows.find((row) => row.path === repository.worktree)
        const directory = basename(repository.worktree)
        if (bound === undefined || dirname(repository.worktree) !== root || !WORKER_REPOSITORY_FOLDER.test(directory))
          return yield* Effect.fail(`Its repositories on ${worker} aren’t ready yet.`)
        repositories.push({ workspaceId: bound.id, worktree: bound.path, directory })
      }
    }
    const plans = yield* Effect.forEach(grouped ? repositories.map((entry) => entry.workspaceId) : [workspace.id], (workspaceId) =>
      setups.workerPlan(taskId, workspaceId).pipe(Effect.map((plan) => ({ workspaceId, plan }))),
    ).pipe(Effect.mapError(() => `Althar couldn’t work out the setup for its folder on ${worker}.`))
    const layouts = plans.flatMap(({ workspaceId, plan }) => (plan?.spec === undefined ? [] : [{ workspaceId, ...plan.spec }]))
    // What the task's files need that the worker lacks and installs itself, into its own folder, before the setup: read
    // in each repository's folder, as its setup runs there.
    const across = yield* Effect.promise(() =>
      needsAcross(all.map((one) => ({ name: one.name, folder: one.within === null ? one.worktree : join(one.worktree, one.within) }))),
    )
    // Two repositories pinning versions of a tool that can't be one install: it doesn't go to a worker, which has one.
    if ('conflict' in across) return yield* Effect.fail(across.conflict)
    const tools = toolsToInstall(needsOn(across.needs, input.readiness))
    const commands = grouped && layouts.length > 0 ? { repositories: layouts } : plans[0]?.plan?.spec
    const setup: WorkerSetup | undefined = tools.length === 0 ? commands : { ...(commands ?? { directory: '', commands: [] }), tools }
    return {
      workspaceId: workspace.id,
      root,
      ...(setup === undefined ? {} : { setup }),
      ...(grouped ? { repositories } : {}),
      /** Keeps each setup's outcome, as opening the folder found it. */
      record: (opened: Pick<WorkerExecution, 'setup' | 'repositorySetup'>) =>
        Effect.forEach(
          plans,
          ({ workspaceId, plan }) =>
            plan === undefined ? Effect.void : plan.record(grouped ? opened.repositorySetup?.[workspaceId] : opened.setup),
          { discard: true },
        ),
    }
  })

/**
 * What keeps a worker from taking an agent's run, from its own check (ADR-103): it hasn't said, its sandbox can't start,
 * or the agent couldn't start there; none where its check found both start. Not whether it is busy: placement says that.
 */
export const unreadyFor = (worker: ProjectWorker, agentId: string): WorkerUnfit | undefined => {
  const readiness = worker.readiness
  if (readiness === undefined) return { kind: 'unchecked' }
  if (!readiness.sandbox.starts)
    return {
      kind: 'sandbox',
      problem: readiness.sandbox.problem,
      ...(readiness.sandbox.fix === undefined ? {} : { fix: readiness.sandbox.fix }),
    }
  const started = readiness.agents?.find((agent) => agent.providerId === agentId)
  return started?.starts === true
    ? undefined
    : { kind: 'agentStarts', agentId, ...(started?.problem === undefined ? {} : { problem: started.problem }) }
}

/**
 * Why a run doesn't open on its worker, in words, or none: one not connected to the project now (nothing is known of it,
 * so nothing opens there), or one its own check didn't find ready for this agent (`unreadyFor`).
 */
export const workerRefusal = (placedOn: ProjectWorker | undefined, workerId: string, agentId: string): string | undefined => {
  if (placedOn === undefined) return workerUnfitWords({ kind: 'gone' }, workerNameOf(workerId))
  const refusal = unreadyFor(placedOn, agentId)
  return refusal === undefined ? undefined : workerUnfitWords(refusal, workerName(placedOn))
}
