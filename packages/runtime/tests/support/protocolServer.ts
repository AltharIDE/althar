import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import type { Server, Who } from '@althar/contracts/conformance'
import { script, type Turn } from '@althar/provider-adapters/testing'
import { readClock } from '@althar/testing/effect'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'

import { connection, services } from '../../src/api/api'
import { jumpLog, serveAs, trimLog } from '../../src/api/testing/index'
import { Secrets } from '../../src/connections/secrets'
import { Queries } from '../../src/read/queries/queries'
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
  /** A client served as `who`, the person's window by default, until the scope closes. */
  const connect = (who: Who = 'person') =>
    Effect.gen(function* () {
      const channel = new MessageChannel()
      yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
      const port = emitterPort(channel.port1, (data) => data)
      yield* clock.run(
        Effect.forkScoped(
          (who === 'person' ? Layer.launch(connection(port, { kind: 'window' })) : serveAs(port, who)).pipe(Effect.provideContext(context)),
        ),
      )
      const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
      return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    })

  const person = yield* connect()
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
    trim: (log) => inRuntime(trimLog(log)),
    jump: (log) => inRuntime(jumpLog(log)),
    // The clock moved on, then the sweep that lets presence go run at once, rather than when its sleep would end.
    lapse: (duration) => Effect.andThen(clock.advance(duration), inRuntime(Effect.andThen(tick('Presence.lapse'), settle()))),
    agent: { id: 'codex', pieces: PIECES },
    turnsAt: (taskId) => inRuntime(Context.get(context, Queries).turnsAt(taskId)),
  } satisfies Server
})
