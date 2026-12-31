import { conformance } from '@althar/contracts/conformance'
import { describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { processServer, underTest } from '../src/index'

/*
 * The protocol's conformance cases against a runtime as a process: the TypeScript one, or the program
 * ALTHAR_RUNTIME_PROGRAM names, on a new person's profile, which it makes.
 */

const program = underTest()

describe(`the protocol, as the ${program.name} runtime serves it as a process`, () => {
  for (const one of conformance)
    it.live(one.name, () =>
      Effect.scoped(Effect.flatMap(processServer(program, 'empty'), (server) => one.run(server))),
    )
})
