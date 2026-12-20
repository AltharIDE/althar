import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { until } from '@althar/testing/effect'
import { AgentRunOutcome, type AgentWorkerHello } from '@althar/worker-protocol'
import { Effect } from 'effect'

import { testAgentWorker } from '../../../../worker-protocol/integration/workerAgentClient'
import { workerCertificates } from '../../../../worker-protocol/integration/workerCertificates'
import { workerExecution } from '../../../src/api/workerWorkspace/execution'
import { configureWorkers, listenWorkers, workerCertificate } from '../../../src/api/workerWorkspace/network'
import { openWorkerStore } from '../../../src/api/workerWorkspace/store'
import { workerTestDirectory } from '../../support/workerTestFiles'

/*
 * The workspace's workers as Settings › Computers lists them and takes one out,
 * through the real listener, its ledger and its pool, with a worker speaking
 * the protocol: it comes online, drops mid-run holding its task's folder,
 * can't be taken out until it has reconnected and said that run stopped, and
 * then is taken out for good.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const projectId = `proj_${'2'.repeat(32)}`
const folderId = `ws_${'4'.repeat(32)}`
const journalId = `wjn_${'3'.repeat(32)}`

const hello = (workerId: string): AgentWorkerHello => ({
  $typeName: 'althar.worker.v1.AgentWorkerHello',
  fetchesFromCodeHost: false,
  keepsTaskFolders: false,
  tearsDown: false,
  runsMcpServers: false,
  bringsHome: false,
  sideBySide: false,
  detachedRuns: [],
  // A worker of version 1: each stream a connection of its own.
  connectionId: '',
  moreDetached: false,
  takesNamedRelease: false,
  anyProject: false,
  reportsSignIn: false,
  signedIn: [],
  release: '',
  reserveBeforeTransfer: false,
  keepsHistory: false,
  histories: [],
  updatesOnRequest: false,
  version: 1,
  workerId,
  journalId,
  capabilities: [
    {
      $typeName: 'althar.worker.v1.AgentWorkerCapability',
      projectId,
      providerId: 'codex',
      workspaceSetup: false,
      managedCommands: false,
      managedPreview: false,
      workspaceSets: false,
      helperAgents: false,
      skillFiles: false,
      helperSkillFiles: false,
      helperCheckouts: false,
      fileReads: false,
      workspaceIndex: false,
      fileWrites: false,
      manyCommands: false,
      terminals: false,
      folderFiles: false,
      folderRuns: false,
      refPuts: false,
      keptHelpers: false,
      fileParts: false,
    },
  ],
})

it.live('keeps a worker that dropped mid-run until it says that run stopped, then takes it out for good', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      const certificate = workerCertificates(root)
      yield* configureWorkers(paths, {
        version: 1,
        address: '127.0.0.1',
        port: 0,
        ca: certificate('home-ca.pem'),
        certificate: certificate('home.pem'),
        key: certificate('home.key'),
      })
      const workerId = yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          return ledger.enroll(await workerCertificate(certificate('enrolled.pem')), projectId)
        } finally {
          ledger.close()
        }
      })
      const listener = yield* listenWorkers(paths, workspaceId)
      if (listener === undefined) return yield* Effect.die('The worker listener was not started')
      const workspace = workerExecution(
        () => listener.agentWorkers,
        () => listener,
      )
      // As the workspace gives it, once its listener is its own: what takes up runs its workers kept.
      listener.agentWorkers.keepRuns(workspace.kept!)
      const connect = () =>
        Effect.acquireRelease(
          Effect.sync(() => testAgentWorker(listener.port, certificate)),
          (worker) => Effect.sync(() => worker.close()),
        )
      const standing = () => workspace.enrolled?.()?.find((one) => one.workerId === workerId)

      // Enrolled, not yet connected; then online, free.
      assert.deepStrictEqual(standing(), { workerId, connected: false, busy: false, providers: [], projectIds: [projectId] })
      const first = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => first.hello(hello(workerId))))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true, busy: false, providers: ['codex'] })

      // A run reserves the task's folder; the worker drops before saying how it ended.
      const pending = listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' })
      const started = yield* Effect.promise(() => first.read())
      if (started?.case !== 'start') return yield* Effect.die('The workspace did not start the run')
      const { runId } = started.value
      first.close()
      yield* Effect.promise(() => pending.then(() => undefined).catch(() => undefined))
      const dropped = yield* until(Effect.sync(standing), (worker) => worker?.connected === false)
      // Offline, it still holds the folder, and the task with it: taking it out now would leave it held for good.
      const { seen: _since, ...away } = dropped ?? { seen: undefined }
      assert.deepStrictEqual(away, { workerId, connected: false, busy: true, providers: [], projectIds: [projectId], folderId })
      // And since when, as it connected, then dropped: said once no stream of it has come back within a lease's time.
      const left = yield* until(Effect.sync(standing), (worker) => worker?.seen?.leftAt !== undefined)
      assert.isNumber(left?.seen?.leftAt)
      assert.strictEqual(
        yield* Effect.flip(workspace.revoke!(workerId)),
        'It went offline during a task. Start it again so it can stop that work, then remove it.',
      )

      // Back, it's asked to settle that run first; until it has, it is at work.
      const back = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => back.hello(hello(workerId))))?.case, 'hello')
      const reconcile = yield* Effect.promise(() => back.read())
      assert.strictEqual(reconcile?.case === 'reconcile' ? reconcile.value.runId : undefined, runId)
      assert.deepInclude(standing(), { connected: true, busy: true, folderId })
      assert.strictEqual(yield* Effect.flip(workspace.revoke!(workerId)), 'It runs a task. Remove it once that finishes.')
      back.send({
        case: 'exit',
        value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
      })
      // The workspace ends that stream once the run is settled: the folder is free, and so is the worker.
      assert.isUndefined(yield* Effect.promise(() => back.read()))
      const settled = yield* until(Effect.sync(standing), (worker) => worker?.connected === false)
      const { seen: _seen, ...gone } = settled ?? { seen: undefined }
      assert.deepStrictEqual(gone, { workerId, connected: false, busy: false, providers: [], projectIds: [projectId] })

      // Now it can be taken out, and it stays out: off the list, a fresh read of the ledger included, and told it was
      // removed when it comes back, so it takes itself off its computer.
      yield* workspace.revoke!(workerId)
      assert.isUndefined(standing())
      const listed = yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          return ledger.workers()
        } finally {
          ledger.close()
        }
      })
      assert.deepStrictEqual(listed, [])
      const refused = yield* connect()
      const answer = yield* Effect.promise(() =>
        refused.hello(hello(workerId)).then(
          (frame) => frame?.case,
          (error: unknown) => (error as { code?: number }).code,
        ),
      )
      assert.strictEqual(answer, 'removed')
      assert.isUndefined(yield* Effect.promise(() => refused.read()))
    }),
  ),
)

it.live('tells a worker connected at Remove that it was removed, and one at work nothing until its run ends', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = workerTestDirectory()
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile, { mode: 0o700 })
      const certificate = workerCertificates(root)
      yield* configureWorkers(paths, {
        version: 1,
        address: '127.0.0.1',
        port: 0,
        ca: certificate('home-ca.pem'),
        certificate: certificate('home.pem'),
        key: certificate('home.key'),
      })
      const workerId = yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          return ledger.enroll(await workerCertificate(certificate('enrolled.pem')), projectId)
        } finally {
          ledger.close()
        }
      })
      const listener = yield* listenWorkers(paths, workspaceId)
      if (listener === undefined) return yield* Effect.die('The worker listener was not started')
      const workspace = workerExecution(
        () => listener.agentWorkers,
        () => listener,
      )
      // As the workspace gives it, once its listener is its own: what takes up runs its workers kept.
      listener.agentWorkers.keepRuns(workspace.kept!)
      const worker = yield* Effect.acquireRelease(
        Effect.sync(() => testAgentWorker(listener.port, certificate)),
        (connected) => Effect.sync(() => connected.close()),
      )
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId))))?.case, 'hello')
      // At work, the pool says it can't be told: the workspace refuses to remove it then.
      const pending = listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' })
      const started = yield* Effect.promise(() => worker.read())
      if (started?.case !== 'start') return yield* Effect.die('The workspace did not start the run')
      assert.isFalse(listener.agentWorkers.remove(workerId))
      worker.send({
        case: 'exit',
        value: {
          $typeName: 'althar.worker.v1.AgentRunExit',
          problem: '',
          workerBusy: false,
          runId: started.value.runId,
          outcome: AgentRunOutcome.STOPPED,
        },
      })
      yield* Effect.promise(() => pending.then(() => undefined).catch(() => undefined))
      assert.isUndefined(yield* Effect.promise(() => worker.read()))

      // Idle, it hears it was removed, and the workspace ends its stream.
      const idle = yield* Effect.acquireRelease(
        Effect.sync(() => testAgentWorker(listener.port, certificate)),
        (connected) => Effect.sync(() => connected.close()),
      )
      assert.strictEqual((yield* Effect.promise(() => idle.hello(hello(workerId))))?.case, 'hello')
      yield* workspace.revoke!(workerId)
      assert.strictEqual((yield* Effect.promise(() => idle.read()))?.case, 'removed')
      assert.isUndefined(yield* Effect.promise(() => idle.read()))
      assert.isFalse(listener.agentWorkers.remove(workerId))
    }),
  ),
)
