import { API_VERSION, WorkspaceId, workspaceVersionWords, type ClientIdentity } from '@althar/contracts'
import { Effect, Schema } from 'effect'

import { Authenticated, readFrame } from '../stream/authentication'
import { TransportReason, transportError } from '../stream/errors'
import { MAX_SOCKET_FRAME, type StreamPort } from '../stream/streamPort'

/** This bridge authenticates only the SSH account's existing socket authority. It never conveys a launch secret. */
export const BridgeRejected = Schema.Struct({
  type: Schema.Literal('BridgeRejected'),
  protocol: Schema.Literal(1),
  reason: TransportReason,
  /** For `ApiVersionMismatch`: the API version the host serves, so the client says which to update. Absent from older hosts. */
  apiVersion: Schema.optional(Schema.Int),
})
const Reply = Schema.Union([Authenticated, BridgeRejected])
export const socketReady = (identity: ClientIdentity) => ({ type: 'Authenticated' as const, identity, apiVersion: API_VERSION })

/** `apiVersion` is the one this client speaks, as the SSH command told the host: this release's, but in a test. */
export const receiveBridgeIdentity = (port: StreamPort, expectedHome: string, apiVersion = API_VERSION) =>
  Effect.gen(function* () {
    yield* Schema.decodeUnknownEffect(WorkspaceId)(expectedHome).pipe(
      Effect.mapError(() => transportError('InvalidConnection', 'Name the expected Althar workspace before connecting.')),
    )
    const reply = yield* Schema.decodeUnknownEffect(Reply)(yield* readFrame(port)).pipe(
      Effect.mapError(() => transportError('AuthenticationFailed', 'The remote host did not return a valid authenticated connection.')),
    )
    if (reply.type === 'BridgeRejected')
      return yield* transportError(
        reply.reason,
        reply.reason === 'ApiVersionMismatch' && reply.apiVersion !== undefined
          ? workspaceVersionWords(reply.apiVersion, apiVersion)
          : 'The remote host refused this connection. Check its service, expected workspace and API version.',
      )
    if (reply.identity.workspaceId !== expectedHome)
      return yield* transportError(
        'HomeMismatch',
        'This server is running a different Althar workspace. Check its identity before reconnecting.',
      )
    if (reply.apiVersion !== apiVersion)
      return yield* transportError('ApiVersionMismatch', workspaceVersionWords(reply.apiVersion, apiVersion))
    if (reply.identity.role !== 'socket')
      return yield* transportError('AuthenticationFailed', 'An SSH bridge cannot grant paired-client or window authority.')
    port.setFrameLimit(MAX_SOCKET_FRAME)
    return reply.identity
  }).pipe(
    Effect.timeoutOrElse({
      duration: '30 seconds',
      orElse: () =>
        Effect.fail(transportError('HostUnavailable', 'The SSH host did not become ready. Check its service and SSH connection.')),
    }),
  )
