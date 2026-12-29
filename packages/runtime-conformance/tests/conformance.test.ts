import { conformance } from '@althar/contracts/conformance'
import { describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { owed, processServer, servedOnly, underTest } from '../src/index'

/*
 * The protocol's conformance cases against a runtime as a process: the TypeScript one, or the program
 * ALTHAR_RUNTIME_PROGRAM names. With ALTHAR_SCENARIOS_SERVED=1 that is the Rust one, which opens only a profile a released
 * Althar opened first and takes no case that makes a call it doesn't serve yet (apps/runtime/owed.json).
 */

const program = underTest()

/** What a case asks beside what makes a project and its tasks, by how its name begins. */
const ASKS: ReadonlyArray<readonly [name: string, calls: ReadonlyArray<string>]> = [
  ['live lane: an agent’s message', ['SayPresence', 'StartSession', 'Send']],
  ['live lane: a lane the client', ['SayPresence', 'StartSession', 'Send']],
  ['live lane: who is looking', ['SayPresence']],
]

const missing = servedOnly() ? owed() : new Set<string>()
const waits = (name: string) => ASKS.some(([begins, calls]) => name.startsWith(begins) && calls.some((call) => missing.has(call)))

describe(`the protocol, as the ${program.name} runtime serves it as a process`, () => {
  for (const one of conformance)
    it.live.skipIf(waits(one.name))(one.name, () =>
      Effect.scoped(Effect.flatMap(processServer(program, servedOnly() ? 'fresh' : 'empty'), (server) => one.run(server))),
    )
})
