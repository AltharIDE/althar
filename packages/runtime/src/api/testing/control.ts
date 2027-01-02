import { createHash } from 'node:crypto'

import type { PortLike } from '@althar/contracts'
import { type OpenedAs, SHORT_SLEEP, type TestAsk } from '@althar/contracts/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { Ledger } from '@althar/persistence-sqlite'
import { Duration, Effect, Layer, Semaphore } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background } from '../../kit/background/background'
import { Instance } from '../../store/instance/instance'
import { envelope } from '../../store/records/envelope'
import { timestamp } from '../../store/records/records'
import { Projects } from '../../workspace/projects/projects'
import { connection, type services } from '../api'
import { ClientIdentities } from '../clients/identities'
import type { Stand } from './stand'

/*
 * What a harness asks of the runtime beyond the wire (`@althar/contracts/testing`, control.ts), done on its store and
 * its background registry: the runtime's own tests ask it in process (tests/support/protocolServer.ts), and a build with
 * the test hooks asks it for its parent (apps/desktop/src/runtime/testing/testControl.ts).
 */

type Services = Layer.Success<ReturnType<typeof services>>

/** The workspace's own log, as the store keeps it, by no project. */
const keptAs = (log: string) => Effect.map(Instance, ({ workspaceId }) => (log === workspaceId ? '' : log))

/** A log's history cut to its last place, as one trimmed would be. */
export const trimLog = (log: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const kept = yield* keptAs(log)
    yield* sql`DELETE FROM change_log_places WHERE log = ${kept} AND sequence < (SELECT max(sequence) FROM change_log_places WHERE log = ${kept})`
  })

/** A change on a project's log, and every place it took ten on, in one transaction: as the log moved and came back. */
export const jumpLog = (log: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const ledger = yield* Ledger
    const kept = yield* keptAs(log)
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const [last] = yield* sql<{ at: number | null }>`SELECT max(sequence) AS at FROM change_log_places WHERE log = ${kept}`
        yield* ledger.notify({
          projectId: log as ProjectId,
          aggregateType: 'thread_item',
          aggregateId: yield* newId(Ids.threadItem),
          aggregateRevision: 1,
        })
        yield* sql`UPDATE change_log_places SET sequence = sequence + 10 WHERE log = ${kept} AND sequence > ${last?.at ?? 0}`
      }),
    )
  })

/**
 * A key for the next client registered, by how many there are: nobody signs with it, and two runtimes keep the same one,
 * so a harness compares what they kept (`next_key`, the Rust runtime's testing/control.rs).
 */
const nextKey = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [clients] = yield* sql<{ count: number }>`SELECT count(*) AS count FROM client_devices`
  return createHash('sha256')
    .update(`client ${clients?.count ?? 0}`)
    .digest('base64url')
})

/** One client registered at a time: two opened together would else count the same, and have one key between them. */
const registering = Semaphore.makeUnsafe(1)

/** A client's port served as another of the person's devices, or as another person's window, until the port closes. */
export const serveAs = (port: PortLike, as: OpenedAs) =>
  Effect.gen(function* () {
    const role = as === 'actor' ? 'socket' : 'paired_device'
    const identities = yield* ClientIdentities
    const name = as === 'actor' ? 'Another person’s window' : 'Phone'
    const { deviceId } = yield* registering.withPermits(1)(
      Effect.flatMap(nextKey, (publicKey) => identities.register({ name, publicKey, role })),
    )
    if (as === 'device') return yield* Layer.launch(connection(port, { kind: 'paired_device', deviceId }))
    // Another person, with a socket of their own: an actor of the workspace's that isn't its person.
    const sql = yield* SqlClient.SqlClient
    const actorId = yield* newId(Ids.actor)
    yield* sql`INSERT INTO actors ${sql.insert({ id: actorId, kind: 'person', displayName: 'Another person', agentId: null, createdAt: yield* timestamp })}`
    yield* sql`UPDATE client_devices SET actor_id = ${actorId} WHERE device_id = ${deviceId}`
    const { workspaceId } = yield* Instance
    return yield* Layer.launch(connection(port, { kind: 'socket' }, { workspaceId, actorId, deviceId, role }))
  })

/** Over once the background work is settled, or failed once it has gone on for a minute, naming what is still in a round. */
const settled = Effect.flatMap(Background, (background) =>
  Effect.raceFirst(
    background.settled,
    Effect.sleep(Duration.millis(SHORT_SLEEP)).pipe(
      Effect.repeat({ times: 60_000 / SHORT_SLEEP - 1 }),
      Effect.andThen(background.running),
      Effect.flatMap((running) =>
        Effect.fail(
          new Error(`Still at work: ${running.flatMap(({ name, busy }) => (busy ? [name] : [])).join(', ') || 'a wake not taken'}`),
        ),
      ),
    ),
  ),
)

/** The runtime started on `stand`, as a harness holds it: what it asks done, each giving its `value`, and a client served as another. */
export const controlOf = (stand: Stand) =>
  Effect.map(Effect.context<Services>(), (context) => {
    const ask = (asked: TestAsk): Effect.Effect<string | null, unknown, Services> => {
      switch (asked.do) {
        case 'settle':
          return Effect.as(settled, null)
        case 'tick':
          return Effect.as(
            Effect.flatMap(Background, (background) => background.tick(asked.loop)),
            null,
          )
        case 'advance':
          return Effect.as(stand.advance(asked.ms), null)
        case 'trim':
          return Effect.as(trimLog(asked.log), null)
        case 'jump':
          return Effect.as(jumpLog(asked.log), null)
        case 'project':
          return Effect.gen(function* () {
            const { path } = asked
            return (yield* (yield* Projects).open({ path, envelope: yield* envelope('project.open', { path }) })).projectId
          })
        case 'ids':
          return Effect.as(stand.seed(asked.seed), null)
        default:
          return Effect.fail(new Error(`A harness can't ask for ${String((asked satisfies never as { do?: unknown }).do)}`))
      }
    }
    return {
      ask: (asked: TestAsk) => ask(asked).pipe(Effect.provideContext(context)),
      serve: (port: PortLike, as: OpenedAs) => serveAs(port, as).pipe(Effect.provideContext(context)),
    }
  })

export type Control = Effect.Success<ReturnType<typeof controlOf>>
