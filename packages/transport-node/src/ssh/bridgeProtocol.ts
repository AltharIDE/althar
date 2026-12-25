import { API_VERSION, ApiError, WorkspaceId, workspaceVersionWords, type ClientIdentity } from '@althar/contracts'
import { Effect, Schema } from 'effect'

import { Authenticated, authenticateApiClient, readFrame, type ClientAuthentication } from '../stream/authentication'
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
/**
 * The bridge to the workspace's socket is open and says nothing for it: the owner's window signs in through it itself,
 * answering the workspace's own challenge with its key (`connect-stdio --device-id`).
 */
export const BridgeOpened = Schema.Struct({ type: Schema.Literal('BridgeOpened'), protocol: Schema.Literal(1) })
export const bridgeOpened = { type: 'BridgeOpened' as const, protocol: 1 as const }
const Reply = Schema.Union([Authenticated, BridgeRejected])
const Opened = Schema.Union([BridgeOpened, BridgeRejected])
/** The workspace didn't take the window as its owner: it knows another key, none, or (a release from before) no owner at all. */
export const ownerRefused = () => transportError('AuthenticationFailed', 'This workspace did not take this window’s key as its owner’s.')
export const socketReady = (identity: ClientIdentity) => ({ type: 'Authenticated' as const, identity, apiVersion: API_VERSION })

/** The bridge's first frame, after the workspace it is to reach is checked: what it says, or that it couldn't. */
const firstFrame = <S extends Schema.Top>(port: StreamPort, expectedHome: string, reply: S) =>
  Effect.gen(function* () {
    yield* Schema.decodeUnknownEffect(WorkspaceId)(expectedHome).pipe(
      Effect.mapError(() => transportError('InvalidConnection', 'Name the expected Althar workspace before connecting.')),
    )
    return yield* Schema.decodeUnknownEffect(reply)(yield* readFrame(port)).pipe(
      Effect.mapError(() => transportError('AuthenticationFailed', 'The remote host did not return a valid authenticated connection.')),
    )
  })

/** What the bridge refused with, as the client's error: for another API version, which of the two to update. */
const refusal = (rejected: typeof BridgeRejected.Type, apiVersion: number) =>
  transportError(
    rejected.reason,
    rejected.reason === 'ApiVersionMismatch' && rejected.apiVersion !== undefined
      ? workspaceVersionWords(rejected.apiVersion, apiVersion)
      : 'The remote host refused this connection. Check its service, expected workspace and API version.',
  )

/** The window that is a workspace's owner, as it signs in over SSH: its device there, and its key's signature. */
export interface SshOwner {
  readonly deviceId: string
  readonly sign: (message: string) => Effect.Effect<string, unknown>
}

/**
 * The owner's window signed in through the bridge (`bridgeOpened`) as the person, by its own key: the workspace's
 * challenge, answered. Any other identity is refused, a socket's too: the window connects as one apart from this.
 */
export const receiveOwnerIdentity = (port: StreamPort, expectedHome: string, owner: SshOwner, apiVersion = API_VERSION) =>
  Effect.gen(function* () {
    const opened = yield* firstFrame(port, expectedHome, Opened)
    if (opened.type === 'BridgeRejected') return yield* refusal(opened, apiVersion)
    // A key that doesn't sign is refused as one the workspace doesn't take.
    const auth: ClientAuthentication = {
      kind: 'device',
      deviceId: owner.deviceId,
      sign: (message) =>
        owner
          .sign(message)
          .pipe(Effect.mapError(() => new ApiError({ reason: 'AuthenticationFailed', message: 'This window’s key didn’t sign.' }))),
    }
    const identity = yield* authenticateApiClient(port, expectedHome, auth, apiVersion).pipe(Effect.mapError(ownerRefused))
    if (identity.role !== 'paired_device' || identity.deviceId !== owner.deviceId) return yield* ownerRefused()
    port.setFrameLimit(MAX_SOCKET_FRAME)
    return identity
  }).pipe(
    Effect.timeoutOrElse({
      duration: '30 seconds',
      orElse: () =>
        Effect.fail(transportError('HostUnavailable', 'The SSH host did not become ready. Check its service and SSH connection.')),
    }),
  )

/** `apiVersion` is the one this client speaks, as the SSH command told the host: this release's, but in a test. */
export const receiveBridgeIdentity = (port: StreamPort, expectedHome: string, apiVersion = API_VERSION) =>
  Effect.gen(function* () {
    const reply = yield* firstFrame(port, expectedHome, Reply)
    if (reply.type === 'BridgeRejected') return yield* refusal(reply, apiVersion)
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
