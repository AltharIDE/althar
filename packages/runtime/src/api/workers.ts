import { type ApiHandlers, ApiError } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { taskWorker } from '../workerExecution'
import { homeCopyFile } from '../homeCopyFile'
import { WorkerSnapshots } from '../WorkerSnapshots'
import { workerPreviewSockets } from '../workerPreviewSockets'
import { RuntimeConfig } from '../Config'
import { Instance } from '../Instance'
import { checkoutNeeds, withNeeds } from '../toolNeeds'
import { Launches } from '../Launches'
import { Busy } from '../Busy'
import { homeWorkers, offlineWorkers, withLoads } from '../homeWorkers'
import type { ApiKit } from './kit'

/**
 * The workers a home enrolled: adding, removing, their projects, and those of a project.
 * What a worker serves back: a launch's preview and its sockets, its files and snapshots.
 */
export const workersHandlers = ({ identity, api, connectionAdmin }: ApiKit) =>
  Effect.gen(function* () {
    const launches = yield* Launches
    const workerSnapshots = yield* WorkerSnapshots
    const previews = workerPreviewSockets(yield* Effect.scope)
    yield* Effect.addFinalizer(() => previews.close)
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const config = yield* RuntimeConfig
    const busy = yield* Busy
    return {
      ListProjectWorkers: ({ projectId }) =>
        api(
          Effect.gen(function* () {
            // Each that runs tasks side by side says how busy it is against its own number, and is busy once full.
            const workers = withLoads(config.workers?.list(projectId) ?? [], yield* busy.workers)
            // Those allowed on it and not connected now, so the window says so rather than leaving them out: never placed on.
            const away = offlineWorkers(config.workers, projectId, workers)
            // What the project's files need that each lacks, for a worker that has checked itself.
            if (workers.every((worker) => worker.readiness === undefined)) return [...workers, ...away]
            return [...withNeeds(workers, yield* checkoutNeeds(projectId).pipe(Effect.orElseSucceed(() => []))), ...away]
          }).pipe(Effect.provideService(Instance, instance)),
        ),
      GetWorkers: () => api(Effect.flatMap(busy.workers, (loads) => homeWorkers(config.workers, loads))),
      // Adding, changing and removing workers is the home's operator's or the person's own client's, as pairing a device
      // is: a device paired over the network can't, nor can an agent's socket on another device.
      RemoveWorker: ({ workerId }) =>
        connectionAdmin(
          config.workers?.revoke === undefined
            ? Effect.fail(new ApiError({ reason: 'WorkersOff', message: 'This home takes no workers.' }))
            : config.workers.revoke(workerId).pipe(Effect.mapError((message) => new ApiError({ reason: 'WorkerNotRemoved', message }))),
        ),
      // Updating a worker only runs its own updater between its runs, as its hourly timer would: any of the home's clients
      // may ask.
      UpdateWorker: ({ workerId }) =>
        config.workers?.update === undefined
          ? Effect.fail(new ApiError({ reason: 'WorkersOff', message: 'This home takes no workers.' }))
          : config.workers.update(workerId).pipe(Effect.mapError((message) => new ApiError({ reason: 'WorkerNotUpdated', message }))),
      CancelWorkerUpdate: ({ workerId }) =>
        config.workers?.cancelUpdate === undefined
          ? Effect.fail(new ApiError({ reason: 'WorkersOff', message: 'This home takes no workers.' }))
          : config.workers.cancelUpdate(workerId).pipe(Effect.mapError((message) => new ApiError({ reason: 'WorkerNotUpdated', message }))),
      AddWorker: ({ publicKey, name, ssh }) =>
        connectionAdmin(
          config.workers?.admin === undefined
            ? Effect.fail(new ApiError({ reason: 'WorkersOff', message: 'This home takes workers only by its operator’s certificates.' }))
            : config.workers.admin
                .add({ publicKey: Buffer.from(publicKey, 'base64url'), name: name.trim(), ssh: ssh?.trim() || null })
                .pipe(Effect.mapError((message) => new ApiError({ reason: 'WorkerNotAdded', message }))),
        ),
      CreateWorkerCode: ({ name }) =>
        connectionAdmin(
          config.workers?.admin === undefined
            ? Effect.fail(new ApiError({ reason: 'WorkersOff', message: 'This home takes workers only by its operator’s certificates.' }))
            : config.workers.admin.code(name).pipe(Effect.mapError((message) => new ApiError({ reason: 'WorkerNotAdded', message }))),
        ),
      SetWorkerAgentsAtOnce: ({ workerId, count }) =>
        connectionAdmin(
          Effect.gen(function* () {
            if (config.workers?.enrolled?.()?.some((one) => one.workerId === workerId) !== true)
              return yield* new ApiError({ reason: 'NotFound', message: 'This home has no such worker.' })
            yield* api(busy.setWorker(workerId, count))
          }),
        ),
      SetWorkerProjects: ({ workerId, projectIds }) =>
        connectionAdmin(
          Effect.gen(function* () {
            const admin = config.workers?.admin
            if (admin === undefined)
              return yield* new ApiError({ reason: 'WorkersOff', message: 'This home’s workers get their projects from its operator.' })
            const wanted = [...new Set(projectIds)]
            const known =
              wanted.length === 0
                ? []
                : yield* sql<{ id: string }>`SELECT id FROM projects WHERE id IN ${sql.in(wanted)}`.pipe(Effect.orDie)
            if (known.length !== wanted.length)
              return yield* new ApiError({ reason: 'NotFound', message: 'That project isn’t on this home.' })
            return yield* admin
              .assign(workerId, wanted)
              .pipe(Effect.mapError((message) => new ApiError({ reason: 'WorkerNotChanged', message })))
          }),
        ),
      ReadLaunchPreview: (input) => api(launches.preview(input)),
      OpenLaunchPreviewSocket: (input) => api(previews.open(launches.previewSocket(input))),
      ReadLaunchPreviewSocket: ({ socket }) => previews.read(socket),
      WriteLaunchPreviewSocket: ({ socket, data }) => previews.write(socket, data),
      CloseLaunchPreviewSocket: ({ socket }) => previews.end(socket),
      ReadWorkerFile: ({ projectId, taskId, workspaceId, relativePath }) =>
        api(
          Effect.gen(function* () {
            const [site] = yield* sql<{ path: string }>`SELECT path FROM workspaces
            WHERE task_id = ${taskId} AND project_id = ${projectId} AND device_id = ${instance.deviceId}
              AND access = 'write' AND state = 'ready'
              AND (${workspaceId ?? null} IS NULL OR id = ${workspaceId ?? null})
            ORDER BY created_at, rowid LIMIT 1`
            const workerId = yield* taskWorker(taskId)
            const read = config.workers?.readFile
            if (site === undefined || workerId === null || read === undefined)
              return yield* new ApiError({ reason: 'NotFound', message: 'This worker file is unavailable.' })
            // Nothing of the task open on its worker: the home's copy is all of its work, read as the worker would read its own.
            const open = config.workers?.holds?.({ workerId, projectId, worktree: site.path }) ?? true
            const file = open
              ? yield* read({ workerId, projectId, worktree: site.path, path: relativePath }).pipe(
                  Effect.mapError((error) => new ApiError({ reason: 'NotFound', message: error.message })),
                )
              : yield* Effect.promise(() => homeCopyFile(site.path, relativePath)).pipe(
                  Effect.flatMap((found) =>
                    found === null
                      ? Effect.fail(new ApiError({ reason: 'NotFound', message: `The task has no file at ${relativePath}.` }))
                      : Effect.succeed(found),
                  ),
                )
            return { sha256: file.sha256, size: file.bytes.byteLength, bodyBase64: Buffer.from(file.bytes).toString('base64') }
          }),
        ),
      PrepareWorkerSnapshot: (input) => api(workerSnapshots.prepare(identity, input)),
      ReadWorkerSnapshotChunk: (input) => workerSnapshots.read(identity, input),
      ReleaseWorkerSnapshot: ({ id }) => workerSnapshots.release(identity, id),
    } satisfies Partial<ApiHandlers>
  })
