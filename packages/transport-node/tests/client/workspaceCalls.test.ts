import { MessageChannel } from 'node:worker_threads'

import { API_VERSION, ApiError, ConnectionInfo, emitterPort, serverProtocol, type ClientIdentity } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Layer, Stream } from 'effect'
import { Rpc, RpcGroup, RpcServer } from 'effect/rpc'

import { apiClient } from '../../src/client/client'

/*
 * A client of a newer release on a workspace of an older one: the workspace says every
 * call it has as the client connects, and the client makes none it doesn't.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const identity: ClientIdentity = { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' }
const info: ConnectionInfo = {
  identity,
  hostDeviceId: `dev_${'4'.repeat(32)}`,
  apiVersion: API_VERSION,
  appVersion: 'older',
  positions: { workspaceId, logs: [{ log: workspaceId, sequence: 0, checkpoint: null }] },
}
/** An older workspace, simulated by one that has only the call that says what it has. */
const Older = RpcGroup.make(Rpc.make('GetConnectionInfo', { payload: {}, success: ConnectionInfo, error: ApiError }))
const older = (said: ConnectionInfo) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() =>
      Effect.sync(() => {
        channel.port1.close()
        channel.port2.close()
      }),
    )
    yield* Effect.forkScoped(
      Layer.launch(
        RpcServer.layer(Older).pipe(
          Layer.provide(Older.toLayer({ GetConnectionInfo: () => Effect.succeed(said) })),
          Layer.provide(serverProtocol(emitterPort(channel.port1))),
        ),
      ),
    )
    const port = emitterPort(channel.port2)
    return {
      ...port,
      close: () => channel.port2.close(),
      closed: (handler: () => void) => port.closed?.(handler) ?? (() => {}),
      setFrameLimit: () => {},
    }
  })

describe('a client on a workspace of an older release', () => {
  it.live('refuses a call its home doesn’t say it has before it goes, and makes the rest', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* apiClient({ port: yield* older({ ...info, has: ['GetConnectionInfo'] }), identity })
        const refused = yield* Effect.flip(api.GetMachine({}))
        assert.instanceOf(refused, ApiError)
        assert.strictEqual(refused.reason, 'WorkspaceLacks')
        assert.strictEqual(refused.detail, 'GetMachine')
        assert.include(refused.message, 'This workspace runs an older Althar')
        assert.strictEqual((yield* Effect.flip(Stream.runDrain(api.Watch({})))).reason, 'WorkspaceLacks')
        assert.deepStrictEqual((yield* api.GetConnectionInfo({})).has, ['GetConnectionInfo'])
        // One a socket can't make on any workspace isn't put down to its age: it goes, and the workspace refuses it as before.
        const went = yield* Effect.exit(api.ListEditors({}))
        assert.include(Exit.isFailure(went) ? Cause.pretty(went.cause) : 'answered', 'Unknown request tag')
      }),
    ),
  )

  it.live('makes every call of a workspace from before workspaces said, as before', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { api } = yield* apiClient({ port: yield* older(info), identity })
        // The call goes, and the workspace doesn't know it.
        const went = yield* Effect.exit(api.GetMachine({}))
        assert.include(Exit.isFailure(went) ? Cause.pretty(went.cause) : 'answered', 'Unknown request tag')
      }),
    ),
  )
})
