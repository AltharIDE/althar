import type { WorkspaceWorkers, ProjectWorker, WorkerTask } from '@althar/contracts'
import { Database } from '@althar/persistence-sqlite'
import { Clock, Effect } from 'effect'
import type { SqlError } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { Busy } from '../../workflow/busy/busy'
import { checkoutNeeds, type Need, withNeeds } from '../../workspace/launches/toolNeeds'
import { workspaceWorkers, offlineWorkers, withLoads } from '../../workspace/workers/workspaceWorkers'
import { WorkerFetches, withAccess } from '../../workspace/workers/workerFetch'
import { tasksOnWorker } from '../../workspace/workers/workerTasks'
import type { QueriesKit } from './kit'

/*
 * The workspace's workers as Settings › Computers and the load popover list them, and a project's as Runs on does: what
 * everything that shows workers reads again every few seconds. Each runs on the store's readers, how busy each worker is
 * among it (Busy's `workers`), so none waits for a write under way nor holds the thread that answers the person, as each
 * did on the writer. What a project's files need, for what each worker lacks of it, is read from its checkouts behind
 * the lists, never on their way (`keptNeeds`).
 */

/** How long what a project's checkouts need stands before a read of its workers reads it again, behind it. */
export const NEEDS_READ_AGAIN = 30_000

/**
 * What a project's checkouts need, as a list of its workers says what each lacks of it: as last read, at once, and none
 * the first time. Where none was read yet, or what was is old, one read of the files starts behind the list (`behind`),
 * one at a time for a project however many lists ask meanwhile, and a later list has what it found. A list never waits
 * on the files, which a slow disk or a mount gone away could hold for as long as it likes.
 */
export const keptNeeds = <R>(
  read: (projectId: string) => Effect.Effect<ReadonlyArray<Need>, never, R>,
  behind: (scan: Effect.Effect<void, never, R>) => Effect.Effect<unknown>,
) => {
  const kept = new Map<string, { readonly at: number; readonly needs: ReadonlyArray<Need> }>()
  const reading = new Set<string>()
  return (projectId: string): Effect.Effect<ReadonlyArray<Need> | undefined> =>
    Effect.gen(function* () {
      const was = kept.get(projectId)
      if ((was === undefined || (yield* Clock.currentTimeMillis) - was.at >= NEEDS_READ_AGAIN) && !reading.has(projectId)) {
        reading.add(projectId)
        const scan = Effect.gen(function* () {
          const needs = yield* read(projectId)
          kept.set(projectId, { at: yield* Clock.currentTimeMillis, needs })
        }).pipe(Effect.ensuring(Effect.sync(() => reading.delete(projectId))))
        yield* behind(scan).pipe(Effect.onError(() => Effect.sync(() => reading.delete(projectId))))
      }
      return was?.needs
    })
}

export const workerReads = ({ run, onReaders, config }: QueriesKit) =>
  Effect.gen(function* () {
    const scope = yield* Effect.scope
    const background = yield* Background
    const needsOf = keptNeeds(
      (projectId) => checkoutNeeds(projectId).pipe(Effect.orElseSucceed((): ReadonlyArray<Need> => [])),
      (scan) =>
        background.fork(
          'Queries.workerNeeds',
          run(onReaders(scan)).pipe(Effect.provideService(Database.ReadPriority, 'background')),
          scope,
        ),
    )

    const fetches = yield* WorkerFetches
    /** What each connected worker's check found of these projects, as last checked, each asked again behind where it is old. */
    const accessOn = (workerId: string, projectIds: ReadonlyArray<string>) =>
      Effect.map(
        Effect.forEach(projectIds, (projectId) => fetches.accessOf(workerId, projectId)),
        (found) => found.flatMap((one) => one ?? []),
      )

    return {
      workers: run(
        onReaders(
          Effect.gen(function* () {
            const listed = yield* workspaceWorkers(config.workers, yield* (yield* Busy).workers)
            // Of a worker that fetches its tasks' code itself (it has checked itself), whether it can fetch each project's.
            const workers = yield* Effect.forEach(listed.workers, (worker) =>
              !worker.connected || worker.readiness === undefined || worker.behind === 'worker'
                ? Effect.succeed(worker)
                : Effect.map(
                    accessOn(
                      worker.workerId,
                      worker.projects.map(({ id }) => id),
                    ),
                    (access) => (access.length === 0 ? worker : { ...worker, access }),
                  ),
            )
            return { ...listed, workers }
          }),
        ),
      ),
      projectWorkers: (projectId: string) =>
        run(
          onReaders(
            Effect.gen(function* () {
              // Each that runs tasks side by side says how busy it is against its own number, and is busy once full.
              const loaded = withLoads(config.workers?.list(projectId) ?? [], yield* (yield* Busy).workers)
              // Whether each that fetches its tasks' code itself can fetch this project's, as its check last found.
              const found = new Map(
                yield* Effect.forEach(loaded, (worker) =>
                  worker.readiness === undefined
                    ? Effect.succeed([worker.workerId, undefined] as const)
                    : Effect.map(fetches.accessOf(worker.workerId, projectId), (access) => [worker.workerId, access] as const),
                ),
              )
              const workers = withAccess(loaded, (workerId) => found.get(workerId))
              // Those allowed on it and not connected now, so the window says so rather than leaving them out: never placed on.
              const away = offlineWorkers(config.workers, projectId, workers)
              // What the project's files need that each lacks, for a worker that has checked itself: as last read.
              if (workers.every((worker) => worker.readiness === undefined)) return [...workers, ...away]
              const needs = yield* needsOf(projectId)
              return [...(needs === undefined ? workers : withNeeds(workers, needs)), ...away]
            }),
          ),
        ),
      // The tasks Remove names before it moves them home: planned or placed on the worker.
      workerTasks: (workerId: string) =>
        run(
          onReaders(
            Effect.map(tasksOnWorker(workerId), (tasks) => ({
              tasks: tasks.map(({ taskId, threadId, title, project, on }): WorkerTask => ({ taskId, threadId, title, project, on })),
            })),
          ),
        ),
    } satisfies {
      readonly workers: Effect.Effect<WorkspaceWorkers, SqlError.SqlError>
      readonly workerTasks: (workerId: string) => Effect.Effect<{ readonly tasks: ReadonlyArray<WorkerTask> }, SqlError.SqlError>
      readonly projectWorkers: (projectId: string) => Effect.Effect<ReadonlyArray<ProjectWorker>, SqlError.SqlError>
    }
  })
