import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { API_VERSION } from '@althar/contracts'
import { receiveBridgeIdentity, streamPort } from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { serveStdio } from '../../src/network/stdioBridge'
import { temporary } from '../support'

/* A client of another major version over SSH: the host says which it serves, so the client says which to update. */

const workspaceId = `home_${'1'.repeat(32)}`

/** What a client hears from the host over SSH, speaking `apiVersion`, of a workspace kept in `profile`. */
const refusal = (profile: string, apiVersion: number) =>
  Effect.gen(function* () {
    const input = new PassThrough()
    const output = new PassThrough()
    const port = streamPort({ readable: output, writable: input })
    yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
    yield* Effect.forkScoped(Effect.exit(serveStdio(profile, workspaceId, apiVersion, { input, output })))
    return yield* Effect.flip(receiveBridgeIdentity(port, workspaceId, apiVersion))
  })

describe('host SSH stdio bridge, to a client of another API version', () => {
  it.live('refuses it saying the version this host serves', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const refused = yield* refusal('/unused', API_VERSION + 1)
        assert.strictEqual(refused.reason, 'ApiVersionMismatch')
        assert.strictEqual(
          refused.message,
          'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.',
        )
      }),
    ),
  )

  it.live('says the workspace’s own parts disagree where its runtime is another release than the host, not that either is older', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // The host speaks the client's version; the runtime it reaches, left running by another release, doesn't.
        const profile = temporary()
        mkdirSync(join(profile, 'api'), { mode: 0o700 })
        const endpoint = {
          protocol: 1,
          homeId: workspaceId,
          apiVersion: API_VERSION + 1,
          address: join(profile, 'api.sock'),
          secret: 'a'.repeat(64),
        }
        writeFileSync(join(profile, 'api/endpoint.json'), JSON.stringify(endpoint), { mode: 0o600 })
        const refused = yield* refusal(profile, API_VERSION)
        assert.strictEqual(refused.reason, 'ApiVersionMismatch')
        assert.strictEqual(
          refused.message,
          'This workspace’s host and its runtime are different releases of Althar. Update Althar on the workspace, then connect again.',
        )
      }),
    ),
  )
})
