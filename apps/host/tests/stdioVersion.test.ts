import { PassThrough } from 'node:stream'

import { API_VERSION } from '@althar/contracts'
import { receiveBridgeIdentity, streamPort } from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { serveStdio } from '../src/stdioBridge'

/* A client of another major version over SSH: the host says which it serves, so the client says which to update. */

const homeId = `home_${'1'.repeat(32)}`

describe('host SSH stdio bridge, to a client of another API version', () => {
  it.live('refuses it saying the version this host serves', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const input = new PassThrough()
        const output = new PassThrough()
        const port = streamPort({ readable: output, writable: input })
        yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
        yield* Effect.forkScoped(Effect.exit(serveStdio('/unused', homeId, API_VERSION + 1, { input, output })))
        const refused = yield* Effect.flip(receiveBridgeIdentity(port, homeId))
        assert.strictEqual(refused.reason, 'ApiVersionMismatch')
        assert.strictEqual(refused.message, 'This home runs an older Althar than this one. Update Althar on the home, then connect again.')
      }),
    ),
  )
})
