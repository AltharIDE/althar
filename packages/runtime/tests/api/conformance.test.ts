import { conformance } from '@althar/contracts/conformance'
import { describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { protocolServer } from '../support/protocolServer'

/*
 * The protocol's conformance cases (shape plan, 1.4), run against a runtime in process: what they say of subscribing,
 * logs read again, commands, objects and the live lane, said over the wire alone, as any server of it is held to.
 */

describe('the protocol, as the runtime serves it', () => {
  for (const one of conformance)
    it.live(one.name, () =>
      Effect.scoped(
        Effect.gen(function* () {
          yield* one.run(yield* protocolServer)
        }),
      ),
    )
})
