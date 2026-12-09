import {
  API_VERSION,
  Api,
  clientProtocol,
  homeTooOldFor,
  homeLacks,
  homeVersionWords,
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

/** Owns only an API connection; never constructs a runtime, opens SQLite or loads provider credentials. */
export const openLocalConnection = (profile: string, expectedHome?: string) =>
  Effect.gen(function* () {
    const endpoint = yield* readLocalEndpoint(profile, expectedHome)
    // A descriptor a crashed launch left names a socket that is gone: nothing listens, as where there is none.
    const port = yield* openApiSocket(endpoint.address).pipe(
      Effect.mapError((error) => (error.why === 'not_listening' ? notListening('HostUnavailable') : error)),
    )
    port.setFrameLimit(AUTH_FRAME_LIMIT)
    const identity = yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
    port.setFrameLimit(MAX_SOCKET_FRAME)
    return { port, identity, networkFingerprint: endpoint.networkFingerprint }
  })

/**
 * Verify the RPC endpoint too, before handing any commands to its caller. Closing the scope disconnects only this client.
 * A call the home doesn't say it has, one of a newer release this connection could make there, is refused before it
 * goes (`homeLacks`).
 */
export const apiClient = (connection: ApiConnection) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(clientProtocol(connection.port))
    const made = yield* RpcClient.make(Api).pipe(Effect.provideContext(context))
    const info = yield* made.GetConnectionInfo({})
    const expected = connection.identity
    if (
      info.identity.homeId !== expected.homeId ||
      info.identity.actorId !== expected.actorId ||
      info.identity.deviceId !== expected.deviceId ||
      info.identity.role !== expected.role
    )
      return yield* transportError('AuthenticationFailed', 'The API endpoint changed its authenticated identity.')
    if (info.apiVersion !== API_VERSION) return yield* transportError('ApiVersionMismatch', homeVersionWords(info.apiVersion))
    if (info.positions.some((place) => place.homeId !== expected.homeId))
      return yield* transportError('HomeMismatch', 'The API endpoint returned history from another home.')
    const api = refusingCalls(made, (tag) => (homeTooOldFor(info, tag) ? homeLacks(tag) : undefined))
    return { api, info }
  }).pipe(
    Effect.timeoutOrElse({
      duration: '10 seconds',
      orElse: () => Effect.fail(transportError('HostUnavailable', 'The authenticated home did not answer its API identity check.')),
    }),
  )
