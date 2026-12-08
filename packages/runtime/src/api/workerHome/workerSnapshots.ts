import { randomBytes } from 'node:crypto'
import {
  ApiError,
  MAX_SNAPSHOT_CHUNK,
  type ClientIdentity,
  type WorkerSnapshot,
  type WorkerSnapshotChunk,
  type WorkerSnapshotChunkRequest,
  type WorkerSnapshotRequest,
  codedError,
  type CodeOf,
} from '@althar/contracts'
import {
  MAX_WORKER_BUNDLE_BYTES,
  MAX_WORKER_REPOSITORIES,
  MAX_WORKER_SET_BYTES,
  WORKER_REPOSITORY_FOLDER,
} from '@althar/worker-protocol/agent-runs'
import { Context, Effect, Exit, Layer, Scope } from 'effect'
import { SqlClient } from 'effect/sql'
import { RuntimeConfig } from '../../store/instance/config'
import { git, treeOf } from '../../kit/git/git'
import { Instance } from '../../store/instance/instance'
import { taskWorker } from '../../store/plans/workerExecution'
import { Connections } from '../../connections/connections'
import { Ledger } from '@althar/persistence-sqlite'
import { refusalWords } from '../../store/tools/toolRefusal'
import { fromWorker } from '../../workspace/workers/workerPush'
import { prepareWorkerWorkspace } from './workerWorkspace'

type Bundle = Effect.Success<ReturnType<typeof prepareWorkerWorkspace>>
interface Exported {
  readonly owner: string
  readonly scope: Scope.Closeable
  readonly bundles: ReadonlyMap<string, Bundle>
}

const MAX_EXPORTS = 4
const MAX_DEVICE_EXPORTS = 2
const ownerOf = (identity: ClientIdentity) => `${identity.homeId}/${identity.actorId}/${identity.deviceId}`
const noSnapshot = () => codedError({ _tag: 'NotFound', what: 'snapshot' })
/** A snapshot not made, by why; the home's copy behind, or the worker's refusal, in their own words. */
const blocked = (why: Exclude<CodeOf<'WorkspaceSnapshotRefused'>['why'], 'unknown'>, said?: string) =>
  codedError({ _tag: 'WorkspaceSnapshotRefused', why }, { reason: 'WorkerUnavailable', ...(said === undefined ? {} : { said }) })

/** A short-lived copy of a verified checkpoint can be downloaded again by the same device after reconnecting. */
export class WorkerSnapshots extends Context.Service<
  WorkerSnapshots,
  {
    prepare(identity: ClientIdentity, input: WorkerSnapshotRequest): Effect.Effect<WorkerSnapshot, ApiError>
    read(identity: ClientIdentity, input: WorkerSnapshotChunkRequest): Effect.Effect<WorkerSnapshotChunk, ApiError>
    release(identity: ClientIdentity, id: string): Effect.Effect<void>
  }
>()('@althar/runtime/WorkerSnapshots') {
  static readonly layer = Layer.effect(
    WorkerSnapshots,
    Effect.gen(function* () {
      const root = yield* Effect.scope
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const config = yield* RuntimeConfig
      const workers = config.workers
      const connections = yield* Connections
      const ledger = yield* Ledger
      const exports = new Map<string, Exported>()
      const reservations = new Map<string, number>()
      let active = 0
      const drop = (id: string) =>
        Effect.suspend(() => {
          const found = exports.get(id)
          if (found === undefined) return Effect.void
          exports.delete(id)
          return Scope.close(found.scope, Exit.void)
        })
      const prepare = (identity: ClientIdentity, input: WorkerSnapshotRequest) =>
        Effect.uninterruptibleMask((restore) =>
          Effect.gen(function* () {
            const owner = ownerOf(identity)
            const pending = reservations.get(owner) ?? 0
            if (identity.homeId !== instance.homeId) return yield* noSnapshot()
            if (
              active + exports.size >= MAX_EXPORTS ||
              pending + [...exports.values()].filter((record) => record.owner === owner).length >= MAX_DEVICE_EXPORTS
            )
              return yield* blocked('downloading')
            reservations.set(owner, pending + 1)
            active++
            const scope = yield* Scope.fork(root, 'sequential')
            const made = yield* Effect.exit(
              restore(
                Effect.gen(function* () {
                  const workspaces = yield* sql<{ id: string; name: string; path: string; state: string }>`
              SELECT w.id, b.slug AS name, w.path, w.state FROM workspaces w
              JOIN repository_bindings b ON b.id = w.binding_id
              WHERE w.task_id = ${input.taskId} AND w.project_id = ${input.projectId}
                AND w.device_id = ${instance.deviceId} AND w.access = 'write'
              ORDER BY b.created_at, b.rowid`
                  const [first] = workspaces
                  if (
                    first === undefined ||
                    workspaces.length > MAX_WORKER_REPOSITORIES ||
                    workspaces.some((entry) => entry.state !== 'ready' || !WORKER_REPOSITORY_FOLDER.test(entry.name)) ||
                    new Set(workspaces.map(({ name }) => name)).size !== workspaces.length
                  )
                    return yield* noSnapshot()
                  const workerId = yield* taskWorker(input.taskId)
                  if (workerId === null) return yield* noSnapshot()
                  // Asked of the worker, its work goes up from there first and comes into the home's copy, as its branch then is;
                  // asked of the home, its copy as it stands. A folder there that took with it what wasn't pushed says so.
                  if (input.source === 'worker') {
                    const unpushed = yield* fromWorker(input.taskId).pipe(
                      Effect.provideService(Connections, connections),
                      Effect.provideService(Ledger, ledger),
                      Effect.provideService(Instance, instance),
                      Effect.provideService(RuntimeConfig, config),
                    )
                    if (unpushed !== null) return yield* blocked('worker_said', refusalWords(unpushed))
                    const behind = workspaces.map(({ path }) => workers?.behind?.(path)).find((one) => one !== undefined)
                    if (behind !== undefined) return yield* blocked('behind', behind)
                  }
                  const bundles = new Map<string, Bundle>()
                  let remaining = MAX_WORKER_SET_BYTES
                  for (const workspace of workspaces) {
                    const bundle = yield* prepareWorkerWorkspace(
                      workspace.path,
                      { maxBytes: Math.min(MAX_WORKER_BUNDLE_BYTES, remaining) },
                      true,
                    )
                    bundles.set(workspace.id, bundle)
                    remaining -= bundle.size
                  }
                  for (const workspace of workspaces) {
                    const bundle = bundles.get(workspace.id)!
                    const head = yield* git(workspace.path, 'rev-parse', '--verify', 'HEAD')
                    if (
                      bundle.head !== head ||
                      bundle.tree !== (yield* treeOf(workspace.path)) ||
                      bundle.index !== (yield* git(workspace.path, 'write-tree'))
                    )
                      return yield* blocked('moved')
                  }
                  return {
                    bundles,
                    repositories: workspaces.map(({ id, name }) => {
                      const bundle = bundles.get(id)!
                      return {
                        workspaceId: id,
                        name,
                        bytes: bundle.size,
                        sha256: bundle.sha256.toString('hex'),
                        head: bundle.head,
                        tree: bundle.tree,
                        index: bundle.index!,
                      }
                    }),
                  }
                }).pipe(Scope.provide(scope)),
              ),
            )
            active--
            const count = (reservations.get(owner) ?? 1) - 1
            if (count === 0) reservations.delete(owner)
            else reservations.set(owner, count)
            if (Exit.isFailure(made)) {
              yield* Scope.close(scope, Exit.void)
              return yield* Effect.failCause(made.cause)
            }
            const id = 'snap_' + randomBytes(16).toString('hex')
            exports.set(id, { owner, scope, bundles: made.value.bundles })
            yield* Effect.forkIn(Effect.sleep('15 minutes').pipe(Effect.andThen(drop(id))), root)
            return { ...input, id, repositories: made.value.repositories }
          }),
        ).pipe(
          Effect.provideService(SqlClient.SqlClient, sql),
          Effect.mapError((error) => (error instanceof ApiError ? error : blocked('unverified'))),
        )
      return WorkerSnapshots.of({
        prepare,
        read: (identity, input) =>
          Effect.gen(function* () {
            const found = exports.get(input.id)
            const bundle = found?.owner === ownerOf(identity) ? found.bundles.get(input.workspaceId) : undefined
            if (bundle === undefined || !Number.isInteger(input.offset) || input.offset < 0 || input.offset >= bundle.size)
              return yield* noSnapshot()
            const length = Math.min(MAX_SNAPSHOT_CHUNK, bundle.size - input.offset)
            const data = yield* bundle.range(input.offset, length).pipe(Effect.mapError(noSnapshot))
            const nextOffset = input.offset + length
            return { bodyBase64: data.toString('base64'), nextOffset, done: nextOffset === bundle.size }
          }),
        release: (identity, id) => Effect.suspend(() => (exports.get(id)?.owner === ownerOf(identity) ? drop(id) : Effect.void)),
      })
    }),
  )
}
