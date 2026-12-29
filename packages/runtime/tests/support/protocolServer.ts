import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, type ClientIdentity, clientProtocol, emitterPort, type MessageSender } from '@althar/contracts'
import type { Server, Who } from '@althar/contracts/conformance'
import type { ProjectId } from '@althar/domain'
import { Ledger } from '@althar/persistence-sqlite'
import { script, type Turn } from '@althar/provider-adapters/testing'
import { readClock } from '@althar/testing/effect'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../src/api/api'
import { ClientIdentities } from '../../src/api/clients/identities'
import { Secrets } from '../../src/connections/secrets'
import { Queries } from '../../src/read/queries/queries'
import { Instance } from '../../src/store/instance/instance'
import { WRITE_EVERY_CHARACTERS } from '../../src/store/threads/threads'
import { Folders } from '../../src/workspace/projects/folders'
import { fakeAgents, fakeConnectors, repository, ROOMY, settle, tick } from './support'

/*
 * The runtime as the protocol's conformance cases run against it (`@althar/contracts/conformance`): a runtime in
 * process, its clients over message channels as a window's, a phone's or another person's socket reach it, and what
 * the wire can't do done to its store and its clock directly. Its clock is one the adapter moves, so time passes for
 * presence without the test waiting on it.
 */

/**
 * What the fake agent says each turn, in pieces, one message: its first line whole in the first, then three saves' worth
 * of a streaming message (`WRITE_EVERY_CHARACTERS`) in a dozen more, as an agent streams one.
 */
const PIECES = [
  'A message that comes in pieces.\n',
  ...Array.from(
    { length: 12 },
    (_, n) => `${`Piece ${n + 1} of what the agent goes on to say. `.repeat(Math.ceil(WRITE_EVERY_CHARACTERS / 160))}\n`,
  ),
]

/** As many turns as a case gives any session, each saying the message. */
const turns: ReadonlyArray<Turn> = Array.from({ length: 12 }, () => PIECES.map((said) => ({ say: said })))

/** A runtime in process, as a conformance case's server, until the scope closes. */
export const protocolServer = Effect.gen(function* () {
  const clock = yield* readClock
  const context = yield* clock.run(
    Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-conformance-work-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents({ script: script({ lead: turns, helper: turns, coordinator: turns, reviewer: turns }) }),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-conformance-accounts-')),
        agentsRoot: mkdtempSync(join(tmpdir(), 'althar-conformance-agents-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
      }),
    ),
  )
  type Served = typeof context extends Context.Context<infer S> ? S : never
  /** Done in the runtime, on its clock. */
  const inRuntime = <A, E, R extends Served>(effect: Effect.Effect<A, E, R>): Effect.Effect<A, E> =>
    clock.run(Effect.provideContext(effect, context as Context.Context<R>))
  const instance = Context.get(context, Instance)
  // The workspace's own log, as the store keeps it, by no project.
  const logOf = (log: string) => (log === instance.workspaceId ? '' : log)

  /** A client served as `sender`, or as an identity a device authenticated as, until the scope closes. */
  const served = (sender: MessageSender, authenticated?: ClientIdentity) =>
    Effect.gen(function* () {
      const channel = new MessageChannel()
      yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
      yield* clock.run(
        Effect.forkScoped(
          Layer.launch(
            connection(
              emitterPort(channel.port1, (data) => data),
              sender,
              authenticated,
            ),
          ).pipe(Effect.provideContext(context)),
        ),
      )
      const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
      return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    })

  /** A device with a key of its own, as pairing records one. */
  const registered = (role: 'paired_device' | 'socket') =>
    inRuntime(
      Effect.flatMap(ClientIdentities, (identities) =>
        identities.register({
          name: role === 'socket' ? 'Another person’s window' : 'Phone',
          publicKey: generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x ?? '',
          role,
        }),
      ),
    )

  const connect = (who: Who = 'person') =>
    Effect.gen(function* () {
      if (who === 'person') return yield* served({ kind: 'window' })
      if (who === 'device') {
        const { deviceId } = yield* registered('paired_device')
        return yield* served({ kind: 'paired_device', deviceId })
      }
      // Another person, with a socket of their own: an actor of the workspace's that isn't its person.
      const { deviceId } = yield* registered('socket')
      const actorId = `act_${randomBytes(16).toString('hex')}`
      yield* inRuntime(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          yield* sql`INSERT INTO actors ${sql.insert({ id: actorId, kind: 'person', displayName: 'Another person', agentId: null, createdAt: new Date().toISOString() })}`
          yield* sql`UPDATE client_devices SET actor_id = ${actorId} WHERE device_id = ${deviceId}`
        }),
      )
      return yield* served({ kind: 'socket' }, { workspaceId: instance.workspaceId, actorId, deviceId, role: 'socket' })
    })

  const person = yield* served({ kind: 'window' })
  const settled = inRuntime(settle())
  return {
    connect,
    settled,
    project: Effect.gen(function* () {
      const grant = yield* inRuntime(Context.get(context, Folders).allow(repository()))
      const project = yield* person.OpenProject({ commandId: `cmd_${randomBytes(16).toString('hex')}`, grant })
      yield* settled
      return project.id
    }),
    trim: (log) =>
      inRuntime(
        Effect.flatMap(
          SqlClient.SqlClient,
          (sql) =>
            sql`DELETE FROM change_log_places WHERE log = ${logOf(log)} AND sequence < (SELECT max(sequence) FROM change_log_places WHERE log = ${logOf(log)})`,
        ),
      ),
    // A change on the project's log, and every place it took ten on, in one transaction: as the log moved and came back.
    jump: (log) =>
      inRuntime(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const ledger = yield* Ledger
          yield* sql.withTransaction(
            Effect.gen(function* () {
              const [last] = yield* sql<{ at: number | null }>`SELECT max(sequence) AS at FROM change_log_places WHERE log = ${logOf(log)}`
              yield* ledger.notify({
                projectId: log as ProjectId,
                aggregateType: 'thread_item',
                aggregateId: `jump_${randomBytes(8).toString('hex')}`,
                aggregateRevision: 1,
              })
              yield* sql`UPDATE change_log_places SET sequence = sequence + 10 WHERE log = ${logOf(log)} AND sequence > ${last?.at ?? 0}`
            }),
          )
        }),
      ),
    // The clock moved on, then the sweep that lets presence go run at once, rather than when its sleep would end.
    lapse: (duration) => Effect.andThen(clock.advance(duration), inRuntime(Effect.andThen(tick('Presence.lapse'), settle()))),
    agent: { id: 'codex', pieces: PIECES },
    turnsAt: (taskId) => inRuntime(Context.get(context, Queries).turnsAt(taskId)),
  } satisfies Server
})
