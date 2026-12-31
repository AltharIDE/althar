import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { until } from '@althar/testing/effect'
import {
  AgentRunOutcome,
  AgentWorkerUpdateOutcome,
  WORKER_PROTOCOL_VERSION,
  WORKER_VERSION_REFUSED,
  type AgentWorkerHello,
} from '@althar/worker-protocol'
import {
  isWorkerBusy,
  WORKER_UPDATE_LOST,
  WORKER_UPDATE_NO_RELEASE,
  WORKER_UPDATE_UNSUPPORTED,
  withWorkerUpdateTiming,
} from '@althar/worker-protocol/agent-runs'
import { Effect } from 'effect'

import { testAgentWorker } from '../../../../worker-protocol/integration/workerAgentClient'
import { workerCertificates } from '../../../../worker-protocol/integration/workerCertificates'
import { workerExecution } from '../../../src/api/workerWorkspace/execution'
import { configureWorkers, listenWorkers, workerCertificate } from '../../../src/api/workerWorkspace/network'
import { openWorkerStore } from '../../../src/api/workerWorkspace/store'
import { workerTestDirectory } from '../../support/workerTestFiles'

/*
 * A worker asked to update now, through the real listener, its ledger and its
 * pool, with a worker speaking the protocol: asked between runs, it hears it
 * at once and is busy until it says how that went; asked at work, it hears it
 * on its next stream, after its run; back on a new release, its update is
 * done. One that can't be asked (an older worker, or one set up by hand) is
 * refused, or, asked while it was away, failed once it connects.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const projectId = `proj_${'2'.repeat(32)}`
const folderId = `ws_${'4'.repeat(32)}`
const journalId = `wjn_${'3'.repeat(32)}`

const hello = (workerId: string, release: string, updatesOnRequest = true, sideBySide = false): AgentWorkerHello => ({
  $typeName: 'althar.worker.v1.AgentWorkerHello',
  fetchesFromCodeHost: false,
  keepsTaskFolders: false,
  tearsDown: false,
  runsMcpServers: false,
  bringsHome: false,
  sideBySide,
  detachedRuns: [],
  // A worker of version 1: each stream a connection of its own.
  connectionId: '',
  moreDetached: false,
  takesNamedRelease: updatesOnRequest,
  anyProject: false,
  reportsSignIn: false,
  signedIn: [],
  release,
  updatesOnRequest,
  reserveBeforeTransfer: false,
  keepsHistory: false,
  histories: [],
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

const said = (outcome: AgentWorkerUpdateOutcome, more: { version?: string; message?: string } = {}) => ({
  case: 'updateState' as const,
  value: {
    $typeName: 'althar.worker.v1.AgentWorkerUpdateState' as const,
    outcome,
    version: more.version ?? '',
    message: more.message ?? '',
  },
})

/** A workspace listening for workers, bringing them to `release` where it names one, with one enrolled, and a way to connect it. */
const homeOf = (release?: string) =>
  Effect.gen(function* () {
    const root = workerTestDirectory()
    const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees'), ...(release === undefined ? {} : { release }) }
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
    const connect = () =>
      Effect.acquireRelease(
        Effect.sync(() => testAgentWorker(listener.port, certificate)),
        (worker) => Effect.sync(() => worker.close()),
      )
    const standing = () => workspace.enrolled?.()?.find((one) => one.workerId === workerId)
    return { workerId, listener, workspace, connect, standing }
  })
const aHome = homeOf('0.3.0')

it.live('brings a worker that connects on another release to its own, and updates one at work anyway where asked', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, workspace, connect, standing } = yield* homeOf('0.3.1')
      assert.strictEqual(workspace.release?.(), '0.3.1')
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      // Named at once as it connects, nobody asking: its own release, between runs.
      const told = yield* Effect.promise(() => worker.read())
      assert.deepInclude(told?.case === 'update' ? told.value : undefined, { release: '0.3.1', anyway: false })
      assert.deepInclude(standing(), { busy: true, update: { state: 'started' } })
      worker.send(said(AgentWorkerUpdateOutcome.WAITING))
      yield* until(Effect.sync(standing), (one) => one?.update?.state === 'waiting')
      // The person says to update anyway: told again now, whatever runs there.
      yield* workspace.update!(workerId, true)
      const anyway = yield* Effect.promise(() => worker.read())
      assert.deepInclude(anyway?.case === 'update' ? anyway.value : undefined, { release: '0.3.1', anyway: true })
      worker.close()
      yield* until(Effect.sync(standing), (one) => one?.connected === false)
      const back = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => back.hello(hello(workerId, '0.3.1'))))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true, release: '0.3.1', update: { state: 'done', version: '0.3.1' } })
    }),
  ),
)

it.live('asks an idle worker at once, keeps work off it while it updates, and is done when it comes back on its workspace’s release', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, listener, workspace, connect, standing } = yield* aHome
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true, busy: false, release: '0.3.0', updatesOnRequest: true })

      yield* workspace.update!(workerId)
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'update')
      // Told, it takes no task until it says how its update went: not offered, and a start there is refused as busy.
      assert.deepInclude(standing(), { busy: true, update: { state: 'started' } })
      assert.isTrue(listener.agentWorkers.list(projectId)[0]?.busy)
      const refused = yield* Effect.promise(() =>
        listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' }).then(
          () => undefined,
          (error: unknown) => error,
        ),
      )
      assert.isTrue(isWorkerBusy(refused))
      // Asked again meanwhile, it isn't told twice; and told, it can't be taken back.
      yield* workspace.update!(workerId)
      assert.strictEqual(yield* Effect.flip(workspace.cancelUpdate!(workerId)), 'Its update has started already, or wasn’t asked for.')

      worker.send(said(AgentWorkerUpdateOutcome.STARTED))
      yield* until(Effect.sync(standing), (one) => one?.update?.state === 'started')
      // Its updater restarts it: the stream drops, and it comes back on the release its workspace asked for, its own.
      worker.close()
      yield* until(Effect.sync(standing), (one) => one?.connected === false)
      assert.deepInclude(standing(), { update: { state: 'started' } })
      const back = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => back.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true, busy: false, release: '0.3.0', update: { state: 'done', version: '0.3.0' } })
    }),
  ),
)

it.live('asks a worker at work once its run ends, on its next stream, and says what its updater found', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, listener, workspace, connect, standing } = yield* aHome
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      const pending = listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' })
      const started = yield* Effect.promise(() => worker.read())
      if (started?.case !== 'start') return yield* Effect.die('The workspace did not start the run')

      // At work: asked, but nothing reaches it on this stream, and it waits for the run, which ends it.
      yield* workspace.update!(workerId)
      assert.deepInclude(standing(), { busy: true, update: { state: 'waiting' } })
      // Not told yet, it can still be taken back; asked again, it is.
      yield* workspace.cancelUpdate!(workerId)
      assert.notProperty(standing(), 'update')
      yield* workspace.update!(workerId)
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

      // Its next stream is between runs, on its workspace's release: what it was asked for, so done, and free again.
      const next = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => next.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      const done = yield* until(Effect.sync(standing), (one) => one?.update?.state === 'done')
      assert.deepInclude(done, { busy: false, update: { state: 'done', version: '0.3.0' } })

      // Asked again there, it's told at once, and its updater finds nothing newer.
      yield* workspace.update!(workerId)
      assert.strictEqual((yield* Effect.promise(() => next.read()))?.case, 'update')
      next.send(said(AgentWorkerUpdateOutcome.CURRENT, { version: '0.3.0' }))
      const current = yield* until(Effect.sync(standing), (one) => one?.update?.state === 'current')
      assert.deepInclude(current, { busy: false, update: { state: 'current', version: '0.3.0' } })

      // Asked again, its updater fails, in its own words.
      yield* workspace.update!(workerId)
      assert.strictEqual((yield* Effect.promise(() => next.read()))?.case, 'update')
      next.send(said(AgentWorkerUpdateOutcome.FAILED, { message: '  No space left on device  ' }))
      const failed = yield* until(Effect.sync(standing), (one) => one?.update?.state === 'failed')
      assert.deepInclude(failed, { busy: false, update: { state: 'failed', message: 'No space left on device' } })
    }),
  ),
)

it.live('asks one waiting on its own work again on the same healthy stream, sooner the first times', () =>
  Effect.scoped(
    Effect.gen(function* () {
      yield* Effect.acquireRelease(
        Effect.sync(() => withWorkerUpdateTiming({ retryMs: 40, retryMaxMs: 60 })),
        (restore) => Effect.sync(restore),
      )
      const { workerId, workspace, connect, standing } = yield* aHome
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      yield* workspace.update!(workerId)
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'update')
      // Something of its own runs: waiting, and said so for the window. It updates before its next task, so it takes none
      // of the workspace's meanwhile.
      worker.send(said(AgentWorkerUpdateOutcome.WAITING, { version: '0.3.1' }))
      const waiting = yield* until(Effect.sync(standing), (one) => one?.update?.state === 'waiting')
      assert.deepInclude(waiting, { connected: true, busy: true })
      // Nothing else happens on its stream, and still it's told again.
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'update')
      worker.send(said(AgentWorkerUpdateOutcome.WAITING))
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'update')
      worker.send(said(AgentWorkerUpdateOutcome.CURRENT, { version: '0.3.0' }))
      yield* until(Effect.sync(standing), (one) => one?.update?.state === 'current')
    }),
  ),
)

it.live('tells no worker the workspace holds for a task, until it lets go of it', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, workspace, connect, standing } = yield* aHome
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      // Reserved for a start, its folder on its way: asked, not told, so it waits.
      const release = workspace.reserve!(workerId, folderId)
      if (release === undefined) return yield* Effect.die('The worker could not be reserved')
      yield* workspace.update!(workerId)
      assert.deepInclude(standing(), { update: { state: 'waiting' } })
      // Let go without a run: told now.
      release()
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'update')
      assert.deepInclude(standing(), { busy: true, update: { state: 'started' } })
    }),
  ),
)

/** A run's end, as its worker says it. */
const exitOf = (runId: string) => ({
  case: 'exit' as const,
  value: {
    $typeName: 'althar.worker.v1.AgentRunExit' as const,
    problem: '',
    workerBusy: false,
    runId,
    outcome: AgentRunOutcome.STOPPED,
  },
})

/** The workspace's next frame on a stream, or `quiet` where none comes within a moment. */
it.live('says an update a run holds back as waiting, and starts nothing new there meanwhile', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, listener, workspace, connect, standing } = yield* aHome
      // A worker that runs tasks side by side: one stream at work on a task, another waiting beside it.
      const working = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => working.hello(hello(workerId, '0.3.0', true, true))))?.case, 'hello')
      const beside = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => beside.hello(hello(workerId, '0.3.0', true, true))))?.case, 'hello')
      void listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' }).catch(() => undefined)
      assert.strictEqual((yield* Effect.promise(() => working.read()))?.case, 'start')

      yield* workspace.update!(workerId)
      // Nothing is being got while the run holds it: it waits, and says so.
      assert.deepInclude(standing(), { connected: true, busy: true, update: { state: 'waiting' } })
      // It updates before its next task: a start meanwhile waits for it, as it does once its update has started, and
      // nothing reaches the stream waiting beside the run.
      assert.isTrue(listener.agentWorkers.list(projectId)[0]?.busy)
      const refused = yield* Effect.promise(() =>
        listener.agentWorkers.start(workerId, { projectId, folderId: `ws_${'5'.repeat(32)}`, providerId: 'codex' }).then(
          () => undefined,
          (error: unknown) => error,
        ),
      )
      assert.isTrue(isWorkerBusy(refused))
      // Refused before anything was sent: the stream beside it hears nothing, and the update still waits.
      assert.deepInclude(standing(), { update: { state: 'waiting' } })
      // Taken back, it takes tasks again.
      yield* workspace.cancelUpdate!(workerId)
      assert.isFalse(listener.agentWorkers.list(projectId)[0]?.busy)
    }),
  ),
)

it.live('tells a worker asked to update as soon as the run it waited on ends, on the stream waiting beside it', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, listener, workspace, connect, standing } = yield* aHome
      const working = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => working.hello(hello(workerId, '0.3.0', true, true))))?.case, 'hello')
      const beside = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => beside.hello(hello(workerId, '0.3.0', true, true))))?.case, 'hello')
      const pending = listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' })
      const started = yield* Effect.promise(() => working.read())
      if (started?.case !== 'start') return yield* Effect.die('The workspace did not start the run')
      yield* workspace.update!(workerId)
      assert.deepInclude(standing(), { update: { state: 'waiting' } })

      // The run ends, and no stream says hello again: the one waiting beside it is told now, not at a retry or a next
      // stream that may never come.
      working.send(exitOf(started.value.runId))
      yield* Effect.promise(() => pending.then(() => undefined).catch(() => undefined))
      assert.strictEqual((yield* Effect.promise(() => beside.read()))?.case, 'update')
      assert.deepInclude(standing(), { busy: true, update: { state: 'started' } })
    }),
  ),
)

it.live('fails one told to update that never comes back, once its time is up', () =>
  Effect.scoped(
    Effect.gen(function* () {
      yield* Effect.acquireRelease(
        Effect.sync(() => withWorkerUpdateTiming({ returnMs: 30 })),
        (restore) => Effect.sync(restore),
      )
      const { workerId, workspace, connect, standing } = yield* aHome
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      yield* workspace.update!(workerId)
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'update')
      worker.send(said(AgentWorkerUpdateOutcome.STARTED))
      worker.close()
      yield* until(Effect.sync(standing), (one) => one?.connected === false)
      const lost = yield* until(Effect.sync(standing), (one) => one?.update?.state === 'failed')
      assert.deepInclude(lost, { update: { state: 'failed', message: WORKER_UPDATE_LOST } })
    }),
  ),
)

it.live('refuses a worker that can’t be asked, fails one asked while away that can’t, and takes back one not started', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, workspace, connect, standing } = yield* aHome

      // Away: asked, then taken back before it connects.
      yield* workspace.update!(workerId)
      assert.deepInclude(standing(), { connected: false, update: { state: 'asked' } })
      yield* workspace.cancelUpdate!(workerId)
      assert.notProperty(standing(), 'update')
      assert.strictEqual(yield* Effect.flip(workspace.cancelUpdate!(workerId)), 'Its update has started already, or wasn’t asked for.')

      // Asked while away, it connects as an older worker that can't be asked: failed, and said why; never sent a frame it
      // doesn't know.
      yield* workspace.update!(workerId)
      const older = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => older.hello(hello(workerId, '0.2.2', false))))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true, busy: false, update: { state: 'failed', message: WORKER_UPDATE_UNSUPPORTED } })
      assert.notProperty(standing(), 'updatesOnRequest')
      // Connected, it's refused at once.
      assert.strictEqual(yield* Effect.flip(workspace.update!(workerId)), WORKER_UPDATE_UNSUPPORTED)
      assert.strictEqual(yield* Effect.flip(workspace.update!(`wrk_${'9'.repeat(32)}`)), 'This workspace has no such worker.')
    }),
  ),
)

it.live('never tells a worker to update where its workspace names no release to bring it to', () =>
  Effect.scoped(
    Effect.gen(function* () {
      // A workspace naming none: told, its worker's updater would find no release asked, stay, and say it's current.
      const { workerId, listener, workspace, connect, standing } = yield* homeOf()
      const worker = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      assert.strictEqual(yield* Effect.flip(workspace.update!(workerId)), WORKER_UPDATE_NO_RELEASE)
      assert.strictEqual(yield* Effect.flip(workspace.update!(workerId, true)), WORKER_UPDATE_NO_RELEASE)
      assert.deepInclude(standing(), { connected: true, busy: false })
      assert.notProperty(standing(), 'update')
      // Nothing reached it: the first it hears is the next run's start.
      void listener.agentWorkers.start(workerId, { projectId, folderId, providerId: 'codex' }).catch(() => undefined)
      assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'start')
    }),
  ),
)

it.live('says which of a worker and its workspace to update where the protocol it speaks keeps it from connecting', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { workerId, connect, standing } = yield* aHome
      // Updated past its workspace: refused in words that say the workspace is the one to update, and said in its list.
      const ahead = yield* connect()
      const refused = yield* Effect.promise(() =>
        ahead.hello({ ...hello(workerId, '0.4.0'), version: WORKER_PROTOCOL_VERSION + 1 }).then(
          () => undefined,
          (error: unknown) => error,
        ),
      )
      assert.include(refused, { details: WORKER_VERSION_REFUSED.workspace })
      assert.deepInclude(standing(), { connected: false, behind: 'workspace' })
      // A version behind its workspace, it connects all the same, and is said to be the one to update.
      const older = yield* connect()
      assert.strictEqual((yield* Effect.promise(() => older.hello(hello(workerId, '0.3.0'))))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true, behind: 'worker' })
      older.close()
      // On its workspace's own version, on a connection of its own, nothing is said of it.
      const back = yield* connect()
      const current = { ...hello(workerId, '0.3.0'), version: WORKER_PROTOCOL_VERSION, connectionId: 'wcn_' + 'a'.repeat(32) }
      assert.strictEqual((yield* Effect.promise(() => back.hello(current)))?.case, 'hello')
      assert.deepInclude(standing(), { connected: true })
      assert.notProperty(standing(), 'behind')
    }),
  ),
)
