import {
  API_VERSION,
  Api,
  clientProtocol,
  workspaceTooOldFor,
  workspaceLacks,
  workspaceVersionWords,
  refusingCalls,
  type ClientIdentity,
} from '@althar/contracts'
import { Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'

import { AUTH_FRAME_LIMIT, authenticateApiClient } from '../stream/authentication'
import { MAX_SOCKET_FRAME } from '../stream/streamPort'
import { notListening, readLocalEndpoint } from './endpoint'
import { transportError } from '../stream/errors'
import { openApiSocket } from '../stream/socket'
import type { StreamPort } from '../stream/streamPort'

export interface ApiConnection {
  readonly port: StreamPort
  readonly identity: ClientIdentity
}

/** The profile's private socket, opened, before anything is said on it: for a client that signs in itself. */
export const openLocalSocket = (profile: string, expectedHome?: string) =>
  Effect.gen(function* () {
    const endpoint = yield* readLocalEndpoint(profile, expectedHome)
    // A descriptor a crashed launch left names a socket that is gone: nothing listens, as where there is none.
    const port = yield* openApiSocket(endpoint.address).pipe(
      Effect.mapError((error) => (error.why === 'not_listening' ? notListening('HostUnavailable') : error)),
    )
    port.setFrameLimit(AUTH_FRAME_LIMIT)
    return { port, endpoint }
  })

/** Owns only an API connection; never constructs a runtime, opens SQLite or loads provider credentials. */
export const openLocalConnection = (profile: string, expectedHome?: string) =>
  Effect.gen(function* () {
    const { port, endpoint } = yield* openLocalSocket(profile, expectedHome)
    const identity = yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
    port.setFrameLimit(MAX_SOCKET_FRAME)
    return { port, identity, networkFingerprint: endpoint.networkFingerprint }
  })

/**
 * Verify the RPC endpoint too, before handing any commands to its caller. Closing the scope disconnects only this client.
 * A call the workspace doesn't say it has, one of a newer release this connection could make there, is refused before it
 * goes (`workspaceLacks`).
 */
export const apiClient = (connection: ApiConnection) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(clientProtocol(connection.port))
    const made = yield* RpcClient.make(Api).pipe(Effect.provideContext(context))
    const info = yield* made.GetConnectionInfo({})
    const expected = connection.identity
    if (
      info.identity.workspaceId !== expected.workspaceId ||
      info.identity.actorId !== expected.actorId ||
      info.identity.deviceId !== expected.deviceId ||
      info.identity.role !== expected.role
    )
      return yield* transportError('AuthenticationFailed', 'The API endpoint changed its authenticated identity.')
    if (info.apiVersion !== API_VERSION) return yield* transportError('ApiVersionMismatch', workspaceVersionWords(info.apiVersion))
    if (info.positions.workspaceId !== expected.workspaceId)
      return yield* transportError('HomeMismatch', 'The API endpoint returned history from another workspace.')
    const api = refusingCalls(made, (tag) => (workspaceTooOldFor(info, tag) ? workspaceLacks(tag) : undefined))
    return { api, info }
  }).pipe(
    Effect.timeoutOrElse({
      duration: '10 seconds',
      orElse: () => Effect.fail(transportError('HostUnavailable', 'The authenticated workspace did not answer its API identity check.')),
    }),
  )
