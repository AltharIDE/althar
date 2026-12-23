import { mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { assert, it } from '@effect/vitest'
import { vi } from 'vitest'
import { DiagnosticOutcome, type AgentWorkerHello } from '@althar/worker-protocol'
import { makeAgentWorkerPool } from '@althar/worker-protocol/agent-runs'
import { bindWorkerHandshake } from '@althar/worker-protocol/grpc'
import { Effect } from 'effect'

import { testAgentWorker } from '../../../../worker-protocol/integration/workerAgentClient'
import { testControlWorker } from '../../../../worker-protocol/integration/workerControlClient'
import { workerCertificates } from '../../../../worker-protocol/integration/workerCertificates'
import { configureWorkers, listenWorkers, workerCertificate } from '../../../src/api/workerWorkspace/network'
import { ledgerBusy, openWorkerStore, withWorkerStore } from '../../../src/api/workerWorkspace/store'
import { workerTestDirectory } from '../../support/workerTestFiles'

/*
 * The workspace's worker listener on its own ledger, with a worker speaking the protocol, while another connection holds the
 * ledger as an operator's command does from its own process (`worker-result` reading it, `worker-cancel` writing it,
 * either committing): what the worker sends meanwhile waits for the ledger, in order, and is answered once the ledger is
 * free, as the ledger keeps it. A ledger held for longer than a grant lasts ends the exchange, as busy.
 */

/** Told each time the workspace's own wiring, `listenWorkers`, finds the ledger busy, through the check it asks. */
const wired = vi.hoisted(() => ({ told: [] as Array<() => void> }))
vi.mock('../../../src/api/workerWorkspace/store', async (original) => {
  const store = await original<typeof import('../../../src/api/workerWorkspace/store')>()
  return {
    ...store,
    ledgerBusy: (error: unknown) => {
      const was = store.ledgerBusy(error)
      if (was) for (const tell of wired.told.splice(0)) tell()
      return was
    },
  }
})

const workspaceId = `home_${'1'.repeat(32)}`
const projectId = `proj_${'2'.repeat(32)}`
const command = { projectId, commandName: 'check' }

/** The workspace's listener on its ledger, telling the test each time it finds the ledger busy; and another connection to hold it. */
const workspace = Effect.gen(function* () {
  const root = workerTestDirectory()
  const profile = join(root, 'profile')
  mkdirSync(profile, { mode: 0o700 })
  const certificate = workerCertificates(root)
  const ledger = yield* Effect.acquireRelease(
    Effect.promise(() => openWorkerStore(profile, workspaceId, Date.now)),
    (ledger) => Effect.sync(() => ledger.close()),
  )
  const workerId = ledger.enroll(yield* Effect.promise(() => workerCertificate(certificate('enrolled.pem'))), projectId)
  const told: Array<() => void> = []
  const busy = (error: unknown) => {
    const was = ledgerBusy(error)
    if (was) for (const tell of told.splice(0)) tell()
    return was
  }
  const listener = yield* Effect.acquireRelease(
    Effect.promise(() =>
      bindWorkerHandshake('127.0.0.1:0', {
        workspaceId,
        certificateAuthorityPem: readFileSync(certificate('home-ca.pem')),
        certificatePem: readFileSync(certificate('home.pem')),
        privateKeyPem: readFileSync(certificate('home.key')),
        workerForCertificate: ledger.workerForCertificate,
        busy,
        diagnostics: ledger,
        agentWorkers: makeAgentWorkerPool({ ...ledger.agents, busy }),
      }),
    ),
    (listener) => Effect.sync(() => listener.close()),
  )
  const other = new DatabaseSync(join(profile, 'workers', 'ledger.sqlite'))
  yield* Effect.addFinalizer(() => Effect.sync(() => other.close()))
  /** Settles once the listener next finds the ledger busy. */
  const nextBusy = () => new Promise<void>((resolve) => told.push(resolve))
  return { certificate, ledger, workerId, port: listener.port, other, nextBusy, ...holding(other, nextBusy) }
})

type Hold = 'reading' | 'writing' | 'committing'

/** Another connection holding the ledger, as an operator's command does; `nextBusy` settles once the listener finds it busy. */
const holding = (other: DatabaseSync, nextBusy: () => Promise<void>) => {
  /** Holds the ledger until the hold it returns is let go. */
  const hold = (how: Hold) => {
    if (how === 'reading') {
      other.exec('BEGIN')
      other.prepare('SELECT count(*) FROM worker_enrollment').get()
    } else other.exec(how === 'writing' ? 'BEGIN IMMEDIATE' : 'BEGIN EXCLUSIVE')
    return () => other.exec('COMMIT')
  }
  return {
    hold,
    /**
     * Holds the ledger while the worker sends, and lets it go once the listener has found it busy, or the worker has its
     * answer first: `heard` says the listener found it busy, so what the worker sent came while it was held, and waited.
     */
    heldWhile: <A>(how: Hold, send: () => Promise<A>) =>
      Effect.promise(async () => {
        const busy = nextBusy()
        const free = hold(how)
        let heard = false
        const answer = send()
        try {
          await Promise.race([busy.then(() => (heard = true)), answer.then(undefined, () => undefined)])
        } finally {
          free()
        }
        return { heard, answer }
      }),
  }
}

/** The worker connected to the listener at `port` and holding the run's grant, as it is once its command has started. */
const started = (port: number, certificate: (name: string) => string, workerId: string, attemptId: string) =>
  Effect.gen(function* () {
    const worker = yield* Effect.acquireRelease(
      Effect.sync(() => testControlWorker(port, certificate)),
      (worker) => Effect.sync(() => worker.close()),
    )
    worker.send({
      payload: {
        case: 'hello',
        value: {
          workerId,
          minVersion: 1,
          maxVersion: 1,
          acceptsDiagnostics: true,
          renewsDiagnosticLease: true,
          streamsDiagnosticLogs: true,
          acceptsProjectCommands: true,
        },
      },
    })
    assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'hello')
    const offer = yield* Effect.promise(() => worker.read())
    if (offer?.case !== 'diagnosticOffer') return yield* Effect.die('Expected the project run on offer')
    assert.strictEqual(offer.value.attemptId, attemptId)
    const { fence } = offer.value
    worker.send({ payload: { case: 'diagnosticClaim', value: { attemptId, fence } } })
    assert.strictEqual((yield* Effect.promise(() => worker.read()))?.case, 'diagnosticStart')
    return { worker, fence }
  })

it.live('answers a project run’s frames once the ledger is free, as the ledger keeps them, and confirms its cancellation', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { certificate, ledger, workerId, port, other, nextBusy, hold, heldWhile } = yield* workspace
      const leaseOf = (attemptId: string) =>
        (other.prepare('SELECT lease_until AS lease FROM project_attempt WHERE id = ?').get(attemptId) as { lease: number }).lease
      // Read, written or committing: a renewal and the output behind it wait for the ledger, and the grant the worker
      // hears of is the one the ledger keeps.
      for (const how of ['reading', 'writing', 'committing'] as const) {
        const attemptId = ledger.enqueue(workerId, command)
        const { worker, fence } = yield* started(port, certificate, workerId, attemptId)
        const granted = leaseOf(attemptId)
        const { heard, answer } = yield* heldWhile(how, () => {
          worker.send({ payload: { case: 'diagnosticRenew', value: { attemptId, fence, sequence: 1 } } })
          worker.send({ payload: { case: 'diagnosticLog', value: { attemptId, fence, offset: 0, output: Buffer.from(`${how}\n`) } } })
          return worker.read()
        })
        assert.isTrue(heard)
        const renewed = yield* Effect.promise(() => answer)
        if (renewed?.case !== 'diagnosticLease') return yield* Effect.die('Expected the renewal answered')
        assert.strictEqual(renewed.value.sequence, 1)
        assert.isAbove(renewed.value.runForMs, 0)
        assert.isAbove(leaseOf(attemptId), granted)
        // Its result is a frame of the stream as well: once the output before it is in, the run settles.
        worker.send({ payload: { case: 'diagnosticResult', value: { attemptId, fence, outcome: DiagnosticOutcome.SUCCEEDED } } })
        assert.isUndefined(yield* Effect.promise(() => worker.read()))
        assert.strictEqual(Buffer.from(ledger.log(attemptId, 0).bytesBase64, 'base64').toString(), `${how}\n`)
        assert.strictEqual(ledger.result(attemptId).state, 'succeeded')
      }

      // Cancelled by an operator, its next renewal waits for the ledger it holds, then hears of the cancellation, and the
      // result it sends once its command has stopped settles the run cancelled, not unknown.
      const attemptId = ledger.enqueue(workerId, command)
      const { worker, fence } = yield* started(port, certificate, workerId, attemptId)
      assert.deepStrictEqual(ledger.cancel(attemptId), { attemptId, state: 'claimed', cancellationRequested: true })
      const { heard, answer } = yield* heldWhile('committing', () => {
        worker.send({ payload: { case: 'diagnosticRenew', value: { attemptId, fence, sequence: 1 } } })
        return worker.read()
      })
      assert.isTrue(heard)
      const cancellation = yield* Effect.promise(() => answer)
      if (cancellation?.case !== 'diagnosticLease') return yield* Effect.die('Expected the renewal answered')
      assert.deepStrictEqual([cancellation.value.sequence, cancellation.value.runForMs], [1, 0])
      worker.send({ payload: { case: 'diagnosticResult', value: { attemptId, fence, outcome: DiagnosticOutcome.CANCELLED } } })
      assert.isUndefined(yield* Effect.promise(() => worker.read()))
      assert.strictEqual(ledger.result(attemptId).state, 'cancelled')

      // Held past any grant, the exchange ends, as busy: the worker stops its command and settles the run when it comes back.
      const next = ledger.enqueue(workerId, command)
      const held = yield* started(port, certificate, workerId, next)
      const busy = nextBusy()
      const release = hold('committing')
      held.worker.send({ payload: { case: 'diagnosticRenew', value: { attemptId: next, fence: held.fence, sequence: 1 } } })
      const ended = yield* Effect.flip(Effect.tryPromise({ try: () => held.worker.read(), catch: (error) => error })).pipe(
        Effect.ensuring(Effect.sync(release)),
      )
      assert.include(String((ended as { details?: unknown }).details), 'worker ledger was busy')
      yield* Effect.promise(() => busy)
      assert.strictEqual(ledger.result(next).state, 'claimed')
    }),
  ),
)

const agentHello = (workerId: string): AgentWorkerHello => ({
  $typeName: 'althar.worker.v1.AgentWorkerHello',
  fetchesFromCodeHost: false,
  keepsTaskFolders: false,
  tearsDown: false,
  runsMcpServers: false,
  bringsHome: false,
  // Side by side: a second stream of it beside the first.
  sideBySide: true,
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
  journalId: `wjn_${'3'.repeat(32)}`,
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

it.live('answers an agent stream’s frames once the ledger is free, rather than call them invalid or stop the workspace', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const { certificate, workerId, port, heldWhile } = yield* workspace
      const streams: Array<ReturnType<typeof testAgentWorker>> = []
      yield* Effect.addFinalizer(() => Effect.sync(() => streams.forEach((worker) => worker.close())))
      // Connected while the ledger is held, as its hello comes. Committing, the ledger can't be read: whose certificate it
      // is waits. Written, its journal waits to be bound.
      for (const how of ['committing', 'writing'] as const) {
        const { heard, answer } = yield* heldWhile(how, () => {
          const worker = testAgentWorker(port, certificate)
          streams.push(worker)
          return worker.hello(agentHello(workerId))
        })
        assert.isTrue(heard)
        assert.strictEqual((yield* Effect.promise(() => answer))?.case, 'hello')
      }
      // On a stream at work, each frame asks again whose certificate it is: a heartbeat waits for it.
      const worker = streams[1]!
      const { heard, answer } = yield* heldWhile('committing', () => {
        worker.send({
          case: 'heartbeat',
          value: {
            $typeName: 'althar.worker.v1.AgentWorkerHeartbeat',
            wantedAgents: [],
            relayNames: [],
            homeAddresses: [],
            wantedServerPrograms: [],
            sequence: 1,
            reportsSignIn: false,
            signedIn: [],
          },
        })
        return worker.read()
      })
      assert.isTrue(heard)
      const heartbeat = yield* Effect.promise(() => answer)
      assert.deepStrictEqual(heartbeat?.case === 'heartbeat' ? heartbeat.value.sequence : heartbeat, 1)
    }),
  ),
)

it.live('takes frames again through the workspace’s own wiring, while an operator holds the ledger', () =>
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
      const operator = <A>(operation: (ledger: Awaited<ReturnType<typeof openWorkerStore>>) => A | Promise<A>) =>
        withWorkerStore(paths.profile, workspaceId, operation)
      const workerId = yield* operator(async (ledger) => ledger.enroll(await workerCertificate(certificate('enrolled.pem')), projectId))
      const listener = yield* listenWorkers(paths, workspaceId)
      if (listener === undefined) return yield* Effect.die('The worker listener was not started')
      const other = new DatabaseSync(join(paths.profile, 'workers', 'ledger.sqlite'))
      yield* Effect.addFinalizer(() => Effect.sync(() => other.close()))
      const { heldWhile } = holding(other, () => new Promise<void>((resolve) => wired.told.push(resolve)))

      // A project run's renewal, the ledger committing.
      const attemptId = yield* operator((ledger) => ledger.enqueue(workerId, command))
      const { worker, fence } = yield* started(listener.port, certificate, workerId, attemptId)
      const renewal = yield* heldWhile('committing', () => {
        worker.send({ payload: { case: 'diagnosticRenew', value: { attemptId, fence, sequence: 1 } } })
        return worker.read()
      })
      assert.isTrue(renewal.heard)
      assert.strictEqual((yield* Effect.promise(() => renewal.answer))?.case, 'diagnosticLease')

      // An agent stream's hello, its journal bound as the ledger is written.
      const agent = yield* Effect.acquireRelease(
        Effect.sync(() => testAgentWorker(listener.port, certificate)),
        (agent) => Effect.sync(() => agent.close()),
      )
      const hello = yield* heldWhile('writing', () => agent.hello(agentHello(workerId)))
      assert.isTrue(hello.heard)
      assert.strictEqual((yield* Effect.promise(() => hello.answer))?.case, 'hello')
    }),
  ),
)
