import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as pause } from 'node:timers/promises'

import { assert, it } from '@effect/vitest'
import { DiagnosticOutcome } from '@althar/worker-protocol'
import { Effect } from 'effect'

import { testControlWorker } from '../../worker-protocol/integration/worker-control-client'
import { workerCertificates } from '../../worker-protocol/integration/worker-certificates'
import { configureWorkers, listenWorkers, workerCertificate } from '../src/workerHome/network'
import { openWorkerStore, withWorkerStore } from '../src/workerHome/store'
import { workerTestDirectory } from './workerTestFiles'

/*
 * A project run cancelled through the real listener and its ledger, with a worker speaking the protocol, while an
 * operator's command holds the ledger for a moment, as `worker-cancel` and `worker-result` do from their own process:
 * the run's output and its renewal wait for the ledger, the renewal is answered with the cancellation, and the run
 * settles cancelled, not unknown. A ledger held for longer than a grant lasts still ends the exchange.
 */

const homeId = `home_${'1'.repeat(32)}`
const projectId = `proj_${'2'.repeat(32)}`

it.live('keeps a project run’s grant while an operator holds the ledger, and confirms its cancellation', () =>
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
        const ledger = await openWorkerStore(paths.profile, homeId, Date.now)
        try {
          return ledger.enroll(await workerCertificate(certificate('enrolled.pem')))
        } finally {
          ledger.close()
        }
      })
      const operator = <A>(operation: (ledger: Awaited<ReturnType<typeof openWorkerStore>>) => A) =>
        withWorkerStore(paths.profile, homeId, operation)
      const queue = () => operator((ledger) => ledger.enqueue(workerId, { projectId, commandName: 'check' }))
      const listener = yield* listenWorkers(paths, homeId)
      if (listener === undefined) return yield* Effect.die('The worker listener was not started')
      // An operator's command, mid-write: the ledger is the other process's until it commits.
      const writer = new DatabaseSync(join(paths.profile, 'workers', 'ledger.sqlite'))
      yield* Effect.addFinalizer(() => Effect.sync(() => writer.close()))
      /** The worker connected and holding the run's grant, as it is once its command has started. */
      const started = (attemptId: string) =>
        Effect.gen(function* () {
          const worker = yield* Effect.acquireRelease(
            Effect.sync(() => testControlWorker(listener.port, certificate)),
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

      const attemptId = yield* queue()
      const { worker, fence } = yield* started(attemptId)
      assert.deepStrictEqual(yield* operator((ledger) => ledger.cancel(attemptId)), {
        attemptId,
        state: 'claimed',
        cancellationRequested: true,
      })
      writer.exec('BEGIN EXCLUSIVE')
      worker.send({
        payload: {
          case: 'diagnosticLog',
          value: { attemptId, fence, offset: 0, output: Buffer.from('Project check completed\n') },
        },
      })
      worker.send({ payload: { case: 'diagnosticRenew', value: { attemptId, fence, sequence: 1 } } })
      const answered = worker.read()
      yield* Effect.promise(() => pause(150))
      writer.exec('COMMIT')
      const cancellation = yield* Effect.promise(() => answered)
      if (cancellation?.case !== 'diagnosticLease') return yield* Effect.die('Expected the renewal answered')
      assert.deepStrictEqual([cancellation.value.sequence, cancellation.value.runForMs], [1, 0])
      assert.strictEqual(
        Buffer.from((yield* operator((ledger) => ledger.log(attemptId, 0))).bytesBase64, 'base64').toString(),
        'Project check completed\n',
      )
      worker.send({ payload: { case: 'diagnosticResult', value: { attemptId, fence, outcome: DiagnosticOutcome.CANCELLED } } })
      assert.isUndefined(yield* Effect.promise(() => worker.read()))
      assert.strictEqual((yield* operator((ledger) => ledger.result(attemptId))).state, 'cancelled')

      // Held past any grant, the exchange ends: the worker stops its command and settles the run when it comes back.
      const next = yield* queue()
      const held = yield* started(next)
      writer.exec('BEGIN EXCLUSIVE')
      held.worker.send({ payload: { case: 'diagnosticRenew', value: { attemptId: next, fence: held.fence, sequence: 1 } } })
      const ended = yield* Effect.flip(Effect.tryPromise({ try: () => held.worker.read(), catch: (error) => error }))
      writer.exec('COMMIT')
      assert.include(String((ended as { details?: unknown }).details), 'Could not complete the worker exchange')
      assert.strictEqual((yield* operator((ledger) => ledger.result(next))).state, 'claimed')
    }),
  ),
)
