import { basename, dirname, join } from 'node:path'

import {
  type ProjectWorker,
  type WorkerReadiness,
  workerAgentUnfit,
  workerName,
  workerNameOf,
  workerOffersModel,
  workerUnfitWords,
} from '@althar/contracts'
import { WORKER_REPOSITORY_FOLDER, type WorkerSetup, type WorkerTeardown } from '@althar/worker-protocol/agent-runs'
import { Effect } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

import type { Setups } from '../launches/setups'
import { needsAcross, needsOn, toolsToInstall } from '../launches/toolNeeds'
import { type AssignedRepository, type WorkerExecution, type WorkerExecutionPlatform, taskWorker } from '../../store/plans/workerExecution'

/** A repository of a task, as its folder on the home has it. */
export interface TaskRepository {
  readonly name: string
  readonly worktree: string
  readonly within: string | null
}

/**
 * How a task's folder opens on its worker, as its lead's start and a command the person runs both open it: its folder,
 * its repositories where it has several, the setup each runs there with the tools the worker installs first, the
 * teardown each recorded beside it, and what keeps each setup's outcome. Fails with words to show, where it can't open there.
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
    }>`SELECT id, path FROM folders WHERE task_id = ${taskId} AND access = 'write'`.pipe(Effect.orDie)
    const folder = rows.find((row) => row.path === worktree)
    if (folder === undefined) return yield* Effect.fail(`Its folder on ${worker} isn’t ready yet.`)
    const grouped = all.length > 1
    const root = grouped ? dirname(worktree) : worktree
    const repositories: AssignedRepository[] = []
    if (grouped) {
      for (const repository of all) {
        const bound = rows.find((row) => row.path === repository.worktree)
        const directory = basename(repository.worktree)
        if (bound === undefined || dirname(repository.worktree) !== root || !WORKER_REPOSITORY_FOLDER.test(directory))
          return yield* Effect.fail(`Its repositories on ${worker} aren’t ready yet.`)
        repositories.push({ folderId: bound.id, worktree: bound.path, directory })
      }
    }
    const plans = yield* Effect.forEach(grouped ? repositories.map((entry) => entry.folderId) : [folder.id], (folderId) =>
      setups.workerPlan(taskId, folderId).pipe(Effect.map((plan) => ({ folderId, plan }))),
    ).pipe(Effect.mapError(() => `Althar couldn’t work out the setup for its folder on ${worker}.`))
    const layouts = plans.flatMap(({ folderId, plan }) => (plan?.spec === undefined ? [] : [{ folderId, ...plan.spec }]))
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
    // What undoes each setup, laid out as it is: the worker runs it just before it lets the task's folder go.
    const undoing = plans.flatMap(({ folderId, plan }) => (plan?.teardown === undefined ? [] : [{ folderId, ...plan.teardown }]))
    const teardown: WorkerTeardown | undefined = grouped && undoing.length > 0 ? { repositories: undoing } : plans[0]?.plan?.teardown
    return {
      folderId: folder.id,
      root,
      ...(setup === undefined ? {} : { setup }),
      ...(teardown === undefined ? {} : { teardown }),
      ...(grouped ? { repositories } : {}),
      /** Said as the folder opens there with its setup: each setup's item in the thread, under way, for the card to read. */
      begins: Effect.forEach(plans, ({ plan }) => plan?.begin ?? Effect.void, { discard: true }),
      /** Keeps each setup's outcome, as opening the folder found it. */
      record: (opened: Pick<WorkerExecution, 'setup' | 'repositorySetup'>) =>
        Effect.forEach(
          plans,
          ({ folderId, plan }) =>
            plan === undefined ? Effect.void : plan.record(grouped ? opened.repositorySetup?.[folderId] : opened.setup),
          { discard: true },
        ),
      /** The folder didn't open after all: each setup said under way says it stopped, kept nowhere, to run again. */
      unfinished: Effect.forEach(plans, ({ plan }) => plan?.unfinished ?? Effect.void, { discard: true }),
    }
  })

/** Why a run cannot start on its assigned worker. */
export const workerRefusal = (worker: ProjectWorker | undefined, workerId: string, agentId: string, model: string | null = null) => {
  const reason = workerAgentUnfit(worker, agentId)
  const name = worker === undefined ? workerNameOf(workerId) : workerName(worker)
  if (reason !== undefined) return workerUnfitWords(reason, name)
  return workerOffersModel(worker, agentId, model) ? undefined : `That model isn’t available on ${name}.`
}

/** A snapshot of what can start where this task is assigned. Undefined means the task runs on the workspace. */
export const workerChoiceFor = (platform: WorkerExecutionPlatform | undefined, projectId: string, taskId: string) =>
  Effect.gen(function* () {
    if (platform === undefined) return undefined
    const workerId = yield* taskWorker(taskId)
    if (workerId === null) return undefined
    const worker = platform.list(projectId).find((one) => one.workerId === workerId)
    return {
      workerId,
      connected: worker !== undefined && worker.offline !== true,
      refuses: (choice: { readonly agentId: string; readonly model: string | null }) =>
        workerRefusal(worker, workerId, choice.agentId, choice.model),
      accepts: (choice: { readonly agentId: string; readonly model: string | null }) =>
        workerRefusal(worker, workerId, choice.agentId, choice.model) === undefined,
    }
  })

/** Why a task's reviewer reads its work on the workspace, not on the task's worker; undefined where it runs there. */
export const reviewerRefusal = (
  platform: WorkerExecutionPlatform | undefined,
  task: { readonly projectId: string; readonly workerId: string; readonly repositories: number },
  choice: { readonly agentId: string; readonly model: string | null },
) =>
  platform?.openReviewer === undefined
    ? 'This workspace can’t start a reviewer on a worker.'
    : task.repositories !== 1
      ? 'A task of several repositories is reviewed on the workspace.'
      : workerRefusal(
          platform.list(task.projectId).find((one) => one.workerId === task.workerId),
          task.workerId,
          choice.agentId,
          choice.model,
        )

/** The worker a choice for a step would run on; null for here. */
export type StepPlace = (choice: { readonly agentId: string; readonly model: string | null }) => string | null

/**
 * Where a task's step runs, for whoever takes it: its lead on the task's worker, its reviewer there too where one can start
 * there. Its sign-in there is the worker's own, so whether it is out of usage goes by this.
 */
export const stepPlaceFor = (
  platform: WorkerExecutionPlatform | undefined,
  task: { readonly projectId: string; readonly taskId: string },
  step: string,
): Effect.Effect<StepPlace, SqlError.SqlError, SqlClient.SqlClient> =>
  Effect.gen(function* () {
    const workerId = step === 'implement' || step === 'settle' || step === 'review' ? yield* taskWorker(task.taskId) : null
    if (workerId === null) return () => null
    if (step !== 'review') return () => workerId
    const sql = yield* SqlClient.SqlClient
    const [folders] = yield* sql<{ count: number }>`
      SELECT count(*) AS count FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.task_id = ${task.taskId} AND w.state = 'ready'`
    const on = { projectId: task.projectId, workerId, repositories: folders?.count ?? 0 }
    return (choice: Parameters<StepPlace>[0]) => (reviewerRefusal(platform, on, choice) === undefined ? workerId : null)
  })
