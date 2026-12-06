import { type ApiHandlers, codedError } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { taskWorker } from '../store/plans/workerExecution'
import { homeCopyFile } from '../kit/files/homeCopyFile'
import { WorkerSnapshots } from './workerHome/workerSnapshots'
import { workerPreviewSockets } from './workerHome/workerPreviewSockets'
import { RuntimeConfig } from '../store/instance/config'
import { Instance } from '../store/instance/instance'
import { checkoutNeeds, withNeeds } from '../workspace/launches/toolNeeds'
import { Launches } from '../workspace/launches/launches'
import { Busy } from '../workflow/busy/busy'
import { homeWorkers, offlineWorkers, withLoads } from '../workspace/workers/homeWorkers'
import type { ApiKit } from './kit'

const off = codedError({ _tag: 'WorkersOff', why: 'none' })
const byCertificates = codedError({ _tag: 'WorkersOff', why: 'certificates' })

/** Refused by what manages the home's workers, in its words: why, and the reason a client released before codes knows it by. */
const refused = (why: 'not_removed' | 'not_updated' | 'not_added' | 'not_changed' | 'file_unread', reason: string) => (said: string) =>
  codedError({ _tag: 'WorkerRefused', why }, { reason, said })

/**
 * The workers a home enrolled: adding, removing, their projects, and those of a project.
 * What a worker serves back: a launch's preview and its sockets, its files and snapshots.
 */
export const workersHandlers = ({ identity, api }: ApiKit) =>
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
      // Adding, changing and removing workers is only the person's own clients', as pairing a device is (`admin` in the
      // calls' rules): a device paired over the network can't, nor can an agent's socket on another device.
      RemoveWorker: ({ workerId }) =>
        config.workers?.revoke === undefined
          ? Effect.fail(off)
          : config.workers.revoke(workerId).pipe(Effect.mapError(refused('not_removed', 'WorkerNotRemoved'))),
      // Updating a worker only runs its own updater between its runs, as its hourly timer would: any of the home's clients
      // may ask.
      UpdateWorker: ({ workerId }) =>
        config.workers?.update === undefined
          ? Effect.fail(off)
          : config.workers.update(workerId).pipe(Effect.mapError(refused('not_updated', 'WorkerNotUpdated'))),
      CancelWorkerUpdate: ({ workerId }) =>
        config.workers?.cancelUpdate === undefined
          ? Effect.fail(off)
          : config.workers.cancelUpdate(workerId).pipe(Effect.mapError(refused('not_updated', 'WorkerNotUpdated'))),
      AddWorker: ({ publicKey, name, ssh }) =>
        config.workers?.admin === undefined
          ? Effect.fail(byCertificates)
          : config.workers.admin
              .add({ publicKey: Buffer.from(publicKey, 'base64url'), name: name.trim(), ssh: ssh?.trim() || null })
              .pipe(Effect.mapError(refused('not_added', 'WorkerNotAdded'))),
      CreateWorkerCode: ({ name }) =>
        config.workers?.admin === undefined
          ? Effect.fail(byCertificates)
          : config.workers.admin.code(name).pipe(Effect.mapError(refused('not_added', 'WorkerNotAdded'))),
      SetWorkerAgentsAtOnce: ({ workerId, count }) =>
        Effect.gen(function* () {
          if (config.workers?.enrolled?.()?.some((one) => one.workerId === workerId) !== true)
            return yield* codedError({ _tag: 'NotFound', what: 'worker' })
          yield* api(busy.setWorker(workerId, count))
        }),
      SetWorkerProjects: ({ workerId, projectIds }) =>
        Effect.gen(function* () {
          const admin = config.workers?.admin
          if (admin === undefined) return yield* codedError({ _tag: 'WorkersOff', why: 'operator' })
          const wanted = [...new Set(projectIds)]
          const known =
            wanted.length === 0 ? [] : yield* sql<{ id: string }>`SELECT id FROM projects WHERE id IN ${sql.in(wanted)}`.pipe(Effect.orDie)
          if (known.length !== wanted.length) return yield* codedError({ _tag: 'NotFound', what: 'project_here' })
          return yield* admin.assign(workerId, wanted).pipe(Effect.mapError(refused('not_changed', 'WorkerNotChanged')))
        }),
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
              return yield* codedError({ _tag: 'NotFound', what: 'worker_file' })
            // Nothing of the task open on its worker: the home's copy is all of its work, read as the worker would read its own.
            const open = config.workers?.holds?.({ workerId, projectId, worktree: site.path }) ?? true
            const file = open
              ? yield* read({ workerId, projectId, worktree: site.path, path: relativePath }).pipe(
                  Effect.mapError((error) => refused('file_unread', 'NotFound')(error.message)),
                )
              : yield* Effect.promise(() => homeCopyFile(site.path, relativePath)).pipe(
                  Effect.flatMap((found) =>
                    found === null
                      ? Effect.fail(codedError({ _tag: 'NotFound', what: 'task_file', name: relativePath }))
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
