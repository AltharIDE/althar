import type { Server } from '@althar/contracts/conformance'
import { script, type Turn } from '@althar/provider-adapters/testing'
import { Duration, Effect, type Scope } from 'effect'

import { homeOn } from './home'
import { processRuntime } from './processRuntime'
import type { Program } from './programs'
import { scriptServer } from './scriptServer'
import { type Seed, seeded } from './seeds'

/*
 * A runtime as a process, as the server the protocol's conformance cases run against (`@althar/contracts/conformance`):
 * its clients come over the channel its parent has, and what the wire can't do is asked of it on the same channel. The
 * runtime's own tests run the cases in process (packages/runtime/tests/support/protocolServer.ts).
 */

/**
 * What the agent says each turn, one message in pieces: its first line whole in the first, then more than three times
 * what the runtime saves of a streaming message at once (2,000 characters) in a dozen more.
 */
const PIECES = [
  'A message that comes in pieces.\n',
  ...Array.from({ length: 12 }, (_, n) => `${`Piece ${n + 1} of what the agent goes on to say. `.repeat(13)}\n`),
]

/** As many turns as a case gives any session, each saying the message. */
const turns: ReadonlyArray<Turn> = Array.from({ length: 12 }, () => PIECES.map((said) => ({ say: said })))

export const CLOCK = '2026-12-01T09:00:00.000Z'

/** The program's server, on a profile of its own making, or a copy of a seed's. */
export const processServer = (program: Program, seed: Seed = 'empty'): Effect.Effect<Server, Error, Scope.Scope> =>
  Effect.gen(function* () {
    const from = yield* Effect.promise(async () => seeded(seed))
    const home = yield* Effect.acquireRelease(
      Effect.sync(() => homeOn(from, CLOCK)),
      (made) => Effect.sync(made.remove),
    )
    const { path } = yield* scriptServer(script({ lead: turns, helper: turns, coordinator: turns, reviewer: turns }))
    const runtime = yield* processRuntime({ program, home, start: { clock: CLOCK, ids: 'conformance' }, script: path })
    const { settled } = runtime
    let projects = 0
    return {
      connect: runtime.connect,
      settled,
      project: Effect.gen(function* () {
        const id = yield* runtime.ask({ do: 'project', path: home.repository(`project-${++projects}`) })
        yield* settled
        return id ?? ''
      }),
      trim: (log) => Effect.asVoid(runtime.ask({ do: 'trim', log })),
      jump: (log) => Effect.asVoid(runtime.ask({ do: 'jump', log })),
      // The clock moved on, then the sweep that lets presence go run at once, whether or not the clock woke it.
      lapse: (duration) =>
        runtime
          .ask({ do: 'advance', ms: Duration.toMillis(duration) })
          .pipe(Effect.andThen(runtime.ask({ do: 'tick', loop: 'Presence.lapse' })), Effect.andThen(settled)),
      agent: { id: 'codex', pieces: PIECES },
    }
  })
