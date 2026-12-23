import type { Readable, Writable } from 'node:stream'

import { API_VERSION } from '@althar/contracts'
import {
  AUTH_FRAME_LIMIT,
  Authenticated,
  bridgeOpened,
  MAX_SOCKET_FRAME,
  openLocalConnection,
  openLocalSocket,
  socketReady,
  streamPort,
  TransportError,
  transportError,
} from '@althar/transport-node'
import { Deferred, Effect, Schema } from 'effect'

import { HostError } from '../config/errors'

export interface BridgeStreams {
  readonly input: Readable & { readonly isTTY?: boolean }
  readonly output: Writable & { readonly isTTY?: boolean }
}
const flush = (output: Writable) =>
  Effect.callback<void, HostError>((resume) => {
    output.write('', (error) =>
      resume(
        error == null ? Effect.void : Effect.fail(new HostError({ code: 'HostUnavailable', message: 'The SSH output stream closed.' })),
      ),
    )
  }).pipe(
    Effect.timeoutOrElse({
      duration: '5 seconds',
      orElse: () => Effect.fail(new HostError({ code: 'HostUnavailable', message: 'The SSH output stream did not drain.' })),
    }),
  )

/**
 * An SSH account reaches the same socket authority it already has locally. This never opens a runtime or reveals its
 * launch secret. For the workspace's owner (`device`), it opens the socket and says nothing on it: the owner's window
 * signs in through it with its own key, which never comes here, and the workspace checks it as any device's.
 */
export const serveStdio = (profile: string, workspaceId: string, apiVersion: number, streams: BridgeStreams, device?: string) =>
  Effect.scoped(
    Effect.gen(function* () {
      if (streams.input.isTTY || streams.output.isTTY)
        return yield* new HostError({
          code: 'InvalidConfig',
          message: 'connect-stdio is a framed client transport. Run it through an Althar SSH client, without a terminal.',
        })
      const front = streamPort({ readable: streams.input, writable: streams.output, maximum: AUTH_FRAME_LIMIT })
      yield* Effect.addFinalizer(() => Effect.sync(() => front.close()))
      let ready = false
      yield* Effect.gen(function* () {
        if (apiVersion !== API_VERSION) return yield* transportError('ApiVersionMismatch', 'The requested API version is incompatible.')
        const local = device === undefined ? yield* openLocalConnection(profile, workspaceId) : yield* openLocalSocket(profile, workspaceId)
        if ('identity' in local) {
          if (local.identity.role !== 'socket')
            return yield* transportError('AuthenticationFailed', 'The host did not grant socket authority.')
          front.setFrameLimit(MAX_SOCKET_FRAME)
          front.post(socketReady(local.identity))
        } else front.post(bridgeOpened)
        ready = true
        // Until the workspace says the owner's window signed in, as that device, only its handshake's small frames pass.
        let signedIn = device === undefined
        const signs = (message: unknown) => Schema.is(Authenticated)(message) && message.identity.deviceId === device
        const done = yield* Deferred.make<void>()
        const end = () => {
          Deferred.doneUnsafe(done, Effect.void)
        }
        const stopInput = front.listen((message) => local.port.post(message))
        const stopOutput = local.port.listen((message) => {
          if (!signedIn && signs(message)) {
            signedIn = true
            local.port.setFrameLimit(MAX_SOCKET_FRAME)
            front.setFrameLimit(MAX_SOCKET_FRAME)
          }
          front.post(message)
        })
        const stopFront = front.closed(end)
        const stopLocal = local.port.closed(end)
        yield* Effect.addFinalizer(() =>
          Effect.sync(() => {
            stopInput()
            stopOutput()
            stopFront()
            stopLocal()
          }),
        )
        yield* Deferred.await(done)
      }).pipe(
        Effect.catch((error) =>
          Effect.gen(function* () {
            const reason = error instanceof TransportError ? error.reason : 'HostUnavailable'
            if (!ready) {
              // The API version this host serves, so the client says which to update: where it is the client's own, the
              // runtime's endpoint was of another, and the client says the workspace's own parts disagree.
              front.post({
                type: 'BridgeRejected',
                protocol: 1,
                reason,
                ...(reason === 'ApiVersionMismatch' ? { apiVersion: API_VERSION } : {}),
              })
              yield* flush(streams.output)
            }
            return yield* new HostError({
              code: 'HostUnavailable',
              message: 'The host could not open this SSH API connection. Check its service, expected workspace and API version.',
            })
          }),
        ),
      )
    }),
  )
