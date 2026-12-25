import { type ApiHandlers, codedError } from '@althar/contracts'
import { Effect } from 'effect'
import type { SecureRandom } from 'effect/crypto'
import type { Ledger } from '@althar/persistence-sqlite'
import { SqlClient } from 'effect/sql'

import { taskWorker } from '../store/plans/workerExecution'
import { homeCopyFile } from '../kit/files/homeCopyFile'
import { WorkerSnapshots } from './workerWorkspace/workerSnapshots'
import { workerPreviewSockets } from './workerWorkspace/workerPreviewSockets'
import { RuntimeConfig } from '../store/instance/config'
import { Instance } from '../store/instance/instance'
import { Launches } from '../workspace/launches/launches'
import { Busy } from '../workflow/busy/busy'
import { Queries } from '../read/queries/queries'
import { removeWorker } from '../workflow/runs/workerRemoval'
import { Runs } from '../workflow/runs/runs'
import { Plans } from '../workflow/plans/plans'
import { Sessions } from '../sessions/sessions'
import type { ApiKit } from './kit'

const off = codedError({ _tag: 'WorkersOff', why: 'none' })
const byCertificates = codedError({ _tag: 'WorkersOff', why: 'certificates' })

/** Refused by what manages the workspace's workers, in its words: why, and the reason a client released before codes knows it by. */
const refused = (why: 'not_removed' | 'not_updated' | 'not_added' | 'not_changed' | 'file_unread', reason: string) => (said: string) =>
  codedError({ _tag: 'WorkerRefused', why }, { reason, said })

/**
 * The workers a workspace enrolled: adding, removing, their projects, and those of a project.
 * What a worker serves back: a launch's preview and its sockets, its files and snapshots.
 */
export const workersHandlers = ({ identity, api, actorId, settingLogged }: ApiKit) =>
  Effect.gen(function* () {
    const launches = yield* Launches
    const workerSnapshots = yield* WorkerSnapshots
    const previews = workerPreviewSockets(yield* Effect.scope)
    yield* Effect.addFinalizer(() => previews.close)
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const config = yield* RuntimeConfig
    const busy = yield* Busy
    const queries = yield* Queries
    const removal = { sessions: yield* Sessions, runs: yield* Runs, plans: yield* Plans, busy }
    // What moving its tasks back writes with: the store, as the person's own moves have it.
    const store = yield* Effect.context<Ledger | Instance | SecureRandom.SecureRandom>()
    return {
      // What everything that shows workers reads again every few seconds, on the store's readers (read/queries/workers.ts).
      ListProjectWorkers: ({ projectId }) => api(queries.projectWorkers(projectId)),
      GetWorkers: () => api(queries.workers),
      // Adding, changing and removing workers is only the person's own clients', as pairing a device is (`admin` in the
      // calls' rules): a device paired over the network can't, nor can an agent's socket on another device.
      // Its tasks come back first, each as Move to the workspace moves it (workflow/runs/workerRemoval.ts).
      RemoveWorker: ({ workerId, stopWork, fromLastTurn }) =>
        config.workers?.revoke === undefined
          ? Effect.fail(off)
          : api(
              Effect.provideContext(
                removeWorker(removal, { workerId, stopWork: stopWork === true, fromLastTurn: fromLastTurn === true, actorId }),
                store,
              ),
            ),
      GetWorkerTasks: ({ workerId }) => api(queries.workerTasks(workerId)),
      // Updating a worker brings it to the workspace's own release, as the workspace does as it connects on another, between its
      // runs or anyway: any of the workspace's clients may ask.
      UpdateWorker: ({ workerId, anyway }) =>
        config.workers?.update === undefined
          ? Effect.fail(off)
          : config.workers.update(workerId, anyway === true).pipe(Effect.mapError(refused('not_updated', 'WorkerNotUpdated'))),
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
          // As the workspace's own (SetAgentsAtOnce): it wakes what waits for a place as it writes, so it is said after.
          yield* api(settingLogged('workerAgentsAtOnce', 'after')(busy.setWorker(workerId, count)))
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
      ReadWorkerFile: ({ projectId, taskId, folderId, relativePath }) =>
        api(
          Effect.gen(function* () {
            const [site] = yield* sql<{ path: string }>`SELECT path FROM folders
            WHERE task_id = ${taskId} AND project_id = ${projectId} AND device_id = ${instance.deviceId}
              AND access = 'write' AND state = 'ready'
              AND (${folderId ?? null} IS NULL OR id = ${folderId ?? null})
            ORDER BY created_at, rowid LIMIT 1`
            const workerId = yield* taskWorker(taskId)
            const read = config.workers?.readFile
            if (site === undefined || workerId === null || read === undefined)
              return yield* codedError({ _tag: 'NotFound', what: 'worker_file' })
            // Nothing of the task open on its worker: the workspace's copy is all of its work, read as the worker would read its own.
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
