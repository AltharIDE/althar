import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, it } from '@effect/vitest'
import { configureWorkers, openWorkerStore, workerCertificate } from '@althar/runtime/workerWorkspace'
import { removeTreeSync } from '@althar/testing'
import { Effect } from 'effect'
import { vi } from 'vitest'

import { AgentRunOutcome, type AgentWorkerHello } from '../../../../packages/worker-protocol/src/index.ts'
import { withWorkerLeavingGrace } from '../../../../packages/worker-protocol/src/agentRuns/agentRuns.ts'
import { testAgentWorker } from '../../../../packages/worker-protocol/integration/workerAgentClient'
import { workerCertificates } from '../../../../packages/worker-protocol/integration/workerCertificates'
import { workersForProfile } from '../../src/runtime/workers'

/** A worker's hello: one agent, Codex, for one project, and the runs it kept going named. */
const helloOf = (workerId: string, projectId: string, journalId = 'wjn_' + '3'.repeat(32)): AgentWorkerHello => ({
  $typeName: 'althar.worker.v1.AgentWorkerHello',
  sideBySide: false,
  detachedRuns: [],
  // A worker of version 1: each stream a connection of its own.
  connectionId: '',
  fetchesFromCodeHost: false,
  keepsTaskFolders: false,
  tearsDown: false,
  runsMcpServers: false,
  moreDetached: false,
  takesNamedRelease: false,
  bringsHome: false,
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
      manyCommands: false,
      terminals: false,
      folderFiles: false,
      folderRuns: false,
      refPuts: false,
      keptHelpers: false,
      fileParts: false,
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
    },
  ],
})

it.live('opens the Desktop profile’s worker listener and exposes only workers granted to the project', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'althar-desktop-worker-'))
      yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(root)))
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile)
      mkdirSync(paths.worktrees)
      // A profile with none takes no workers yet: nothing listens, and the transport isn't loaded until one is added.
      const fresh = yield* workersForProfile(paths)
      assert.isUndefined(yield* fresh.listen('home_' + '1'.repeat(32)))
      assert.isNull(fresh.execution.enrolled?.() ?? null)
      assert.deepStrictEqual(fresh.execution.list('proj_' + '2'.repeat(32)), [])
      const certificates = workerCertificates(root)
      yield* configureWorkers(paths, {
        version: 1,
        address: '127.0.0.1',
        port: 0,
        ca: certificates('home-ca.pem'),
        certificate: certificates('home.pem'),
        key: certificates('home.key'),
      })
      const workspaceId = 'home_' + '1'.repeat(32)
      const projectId = 'proj_' + '2'.repeat(32)
      const workerId = yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          return ledger.enroll(await workerCertificate(certificates('enrolled.pem')), projectId)
        } finally {
          ledger.close()
        }
      })
      const changes: string[] = []
      // A worker is said gone once it hasn't come back for a while: a short while here.
      yield* Effect.acquireRelease(
        Effect.sync(() => withWorkerLeavingGrace(50)),
        (restore) => Effect.sync(restore),
      )
      const home = yield* workersForProfile(paths, (outcome) => void changes.push(outcome))
      assert.deepStrictEqual(home.execution.list(projectId), [])
      yield* Effect.scoped(
        Effect.gen(function* () {
          const port = yield* home.listen(workspaceId)
          if (port === undefined) throw new Error('The configured listener should open a port')
          yield* Effect.scoped(
            Effect.gen(function* () {
              const worker = yield* Effect.acquireRelease(
                Effect.sync(() => testAgentWorker(port, certificates)),
                (worker) => Effect.sync(() => worker.close()),
              )
              const hello = yield* Effect.promise(() => worker.hello(helloOf(workerId, projectId)))
              assert.strictEqual(hello?.case, 'hello')
              assert.deepStrictEqual(home.execution.list(projectId), [{ workerId, providers: ['codex'], busy: false }])
              assert.deepStrictEqual(home.execution.list('proj_' + '9'.repeat(32)), [])
              assert.deepStrictEqual(changes, ['connected'])
              // The ledger keeps when it connected, for the window to tell it from one that never has.
              const seen = home.execution.enrolled?.()?.find((one) => one.workerId === workerId)?.seen
              assert.isNumber(seen?.connectedAt)
              assert.isUndefined(seen?.leftAt)
            }),
          )
          yield* Effect.promise(() => vi.waitFor(() => assert.deepStrictEqual(changes, ['connected', 'disconnected'])))
          assert.isNumber(home.execution.enrolled?.()?.find((one) => one.workerId === workerId)?.seen?.leftAt)
          // Where it asks workers to reach it: this computer's own addresses, each on the port it listens on.
          assert.isTrue((home.execution.addresses?.() ?? []).every((address) => address.endsWith(`:${String(port)}`)))
        }),
      )
      assert.deepStrictEqual(home.execution.list(projectId), [])
    }),
  ),
)

it.live('passes on that the person said to update a worker anyway, whatever runs there', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'althar-desktop-worker-'))
      yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(root)))
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile)
      mkdirSync(paths.worktrees)
      const certificates = workerCertificates(root)
      yield* configureWorkers(paths, {
        version: 1,
        address: '127.0.0.1',
        port: 0,
        ca: certificates('home-ca.pem'),
        certificate: certificates('home.pem'),
        key: certificates('home.key'),
      })
      const workspaceId = 'home_' + '1'.repeat(32)
      const projectId = 'proj_' + '2'.repeat(32)
      const workerId = yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          return ledger.enroll(await workerCertificate(certificates('enrolled.pem')), projectId)
        } finally {
          ledger.close()
        }
      })
      const home = yield* workersForProfile(paths)
      const port = yield* home.listen(workspaceId)
      if (port === undefined) throw new Error('The configured listener should open a port')
      const worker = yield* Effect.acquireRelease(
        Effect.sync(() => testAgentWorker(port, certificates)),
        (worker) => Effect.sync(() => worker.close()),
      )
      const hello = { ...helloOf(workerId, projectId), updatesOnRequest: true, takesNamedRelease: true, release: '0.0.1' }
      assert.strictEqual((yield* Effect.promise(() => worker.hello(hello)))?.case, 'hello')
      yield* home.execution.update!(workerId, true)
      const told = yield* Effect.promise(() => worker.read())
      assert.deepInclude(told?.case === 'update' ? told.value : {}, { anyway: true })
    }),
  ),
)

it.live('reconciles the run a worker was left holding when the workspace restarted, so the worker holds no finished task', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'althar-desktop-worker-'))
      yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(root)))
      const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
      mkdirSync(paths.profile)
      mkdirSync(paths.worktrees)
      const certificates = workerCertificates(root)
      yield* configureWorkers(paths, {
        version: 1,
        address: '127.0.0.1',
        port: 0,
        ca: certificates('home-ca.pem'),
        certificate: certificates('home.pem'),
        key: certificates('home.key'),
      })
      const workspaceId = 'home_' + '1'.repeat(32)
      const projectId = 'proj_' + '2'.repeat(32)
      const folderId = 'ws_' + '4'.repeat(32)
      const runId = 'war_' + '5'.repeat(32)
      const workerId = yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          return ledger.enroll(await workerCertificate(certificates('enrolled.pem')), projectId)
        } finally {
          ledger.close()
        }
      })
      // The worker connects once, so the workspace knows its journal; then the workspace goes with a task's run there under way.
      yield* Effect.scoped(
        Effect.gen(function* () {
          const home = yield* workersForProfile(paths)
          const port = yield* home.listen(workspaceId)
          if (port === undefined) throw new Error('The configured listener should open a port')
          const worker = yield* Effect.acquireRelease(
            Effect.sync(() => testAgentWorker(port, certificates)),
            (worker) => Effect.sync(() => worker.close()),
          )
          assert.strictEqual((yield* Effect.promise(() => worker.hello(helloOf(workerId, projectId))))?.case, 'hello')
        }),
      )
      yield* Effect.promise(async () => {
        const ledger = await openWorkerStore(paths.profile, workspaceId, Date.now)
        try {
          assert.isTrue(ledger.agents.begin(workerId, { runId, projectId, providerId: 'codex', folderId }))
        } finally {
          ledger.close()
        }
      })
      // Started again, the workspace has the run outstanding: the worker holds that task's folder, though nothing of it runs.
      const home = yield* workersForProfile(paths)
      const port = yield* home.listen(workspaceId)
      if (port === undefined) throw new Error('The configured listener should open a port')
      assert.strictEqual(home.execution.enrolled?.()?.find((one) => one.workerId === workerId)?.folderId, folderId)
      const worker = yield* Effect.acquireRelease(
        Effect.sync(() => testAgentWorker(port, certificates)),
        (worker) => Effect.sync(() => worker.close()),
      )
      assert.strictEqual((yield* Effect.promise(() => worker.hello(helloOf(workerId, projectId))))?.case, 'hello')
      // The workspace asks it about that run as it connects, rather than leaving it held for good.
      const reconcile = yield* Effect.promise(() => worker.read())
      assert.strictEqual(reconcile?.case, 'reconcile')
      assert.strictEqual(reconcile?.case === 'reconcile' ? reconcile.value.runId : undefined, runId)
      worker.send({
        case: 'exit',
        value: { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId, outcome: AgentRunOutcome.STOPPED },
      })
      yield* Effect.promise(() =>
        vi.waitFor(() => {
          const now = home.execution.enrolled?.()?.find((one) => one.workerId === workerId)
          assert.isUndefined(now?.folderId)
        }),
      )
    }),
  ),
)
