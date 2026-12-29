import {
  API_VERSION,
  ApiError,
  ClientChallenge,
  type HttpsWorkspaceTarget,
  type PermissionApproval,
  clientChallengeMessage,
  workspaceVersionWords,
} from '@althar/contracts'
import { Effect, Schema } from 'effect'
import WebSocket, { createWebSocketStream, WebSocketServer } from 'ws'

import { AUTH_FRAME_LIMIT, Authenticated, readFrame } from '../stream/authentication'
import { httpsJson, workspaceHttpsAgent, httpsOrigin, type WorkspaceDial } from './https'
import { streamPort, MAX_SOCKET_FRAME } from '../stream/streamPort'
import { transportError, type TransportError } from '../stream/errors'

export const webSocketServer = () =>
  new WebSocketServer({ noServer: true, clientTracking: false, perMessageDeflate: false, maxPayload: MAX_SOCKET_FRAME + 4 })
export type WorkspaceWebSocket = WebSocket

/** Reuse the socket codec, queue bounds and auth-to-RPC handoff over binary WebSocket byte streams. */
export const webSocketPort = (socket: WebSocket) => {
  socket.on('error', () => undefined)
  socket.on('message', (_data, binary) => {
    if (!binary) socket.terminate()
  })
  const duplex = createWebSocketStream(socket)
  return streamPort({ readable: duplex, writable: duplex })
}

/** How a saved connection trusts its workspace: the roots and pin it was paired with, its authority among them where it had one. */
const trustOf = (target: HttpsWorkspaceTarget, tlsCertificate: string) => ({
  tlsKeyPin: target.tlsKeyPin,
  tlsCertificate,
  ...(target.tlsAuthority === undefined ? {} : { tlsAuthority: target.tlsAuthority }),
})

const deviceProof = (
  target: HttpsWorkspaceTarget,
  sign: (message: string) => Effect.Effect<string, ApiError | TransportError>,
  dial?: WorkspaceDial,
) =>
  Effect.gen(function* () {
    const origin = httpsOrigin(target.origin)
    if (target.tlsCertificate === undefined)
      return yield* transportError(
        'InvalidConnection',
        'This saved connection needs the workspace’s certificate. Pair it again with a new code.',
      )
    const agent = yield* workspaceHttpsAgent(origin, trustOf(target, target.tlsCertificate), dial)
    const challenge = yield* Schema.decodeUnknownEffect(ClientChallenge)(
      // Asked before the two agree on a version, as a workspace of another release reads it: its id under `homeId`.
      yield* httpsJson(origin, '/v1/connections/challenge', agent, { homeId: target.workspaceId, deviceId: target.deviceId }),
    ).pipe(Effect.mapError(() => transportError('AuthenticationFailed', 'The workspace returned an invalid device challenge.')))
    if (challenge.workspaceId !== target.workspaceId || challenge.deviceId !== target.deviceId)
      return yield* transportError('AuthenticationFailed', 'The workspace returned another device or workspace identity.')
    // The workspace says its API's major version first, so one of another is told apart from a workspace that isn't this one.
    if (challenge.apiVersion !== API_VERSION)
      return yield* transportError('ApiVersionMismatch', workspaceVersionWords(challenge.apiVersion))
    const proof = { challenge: Schema.encodeSync(ClientChallenge)(challenge), signature: yield* sign(clientChallengeMessage(challenge)) }
    return { agent, origin, authorization: `Althar-Device ${Buffer.from(JSON.stringify(proof)).toString('base64url')}` }
  })

export const prepareApprovalKeyEnrollment = (target: HttpsWorkspaceTarget, sign: Parameters<typeof deviceProof>[1]) =>
  Effect.scoped(
    Effect.gen(function* () {
      const { agent, origin, authorization } = yield* deviceProof(target, sign)
      const { path } = yield* Schema.decodeUnknownEffect(
        Schema.Struct({ path: Schema.String.check(Schema.isPattern(/^\/enroll-approval-key#[A-Za-z0-9_-]{43}$/)) }),
      )(yield* httpsJson(origin, '/v1/approval-keys', agent, {}, authorization))
      return new URL(path, origin).href
    }).pipe(
      Effect.mapError(() =>
        transportError('ApprovalUnavailable', 'The workspace could not start security key setup. Check that the administrator enabled it.'),
      ),
    ),
  )

/** Prepares the browser ceremony without granting the transport key authority to answer the request. */
export const preparePermissionApproval = (
  target: HttpsWorkspaceTarget,
  sign: Parameters<typeof deviceProof>[1],
  action: PermissionApproval,
) =>
  Effect.scoped(
    Effect.gen(function* () {
      const { origin, agent, authorization } = yield* deviceProof(target, sign)
      const response = yield* httpsJson(origin, '/v1/permission-approvals', agent, action, authorization)
      const { path } = yield* Schema.decodeUnknownEffect(
        Schema.Struct({ path: Schema.String.check(Schema.isPattern(/^\/approve-permission#[A-Za-z0-9_-]{43}$/)) }),
      )(response)
      const url = new URL(path, origin)
      const wait = Effect.scoped(
        Effect.gen(function* () {
          if (target.tlsCertificate === undefined) return yield* transportError('ApprovalUnavailable', 'Pair this workspace again.')
          const secure = yield* workspaceHttpsAgent(origin, trustOf(target, target.tlsCertificate))
          const code = url.hash.slice(1)
          for (;;) {
            const result = yield* Schema.decodeUnknownEffect(Schema.Struct({ state: Schema.Literals(['pending', 'refused', 'accepted']) }))(
              yield* httpsJson(origin, '/v1/permission-approvals/result', secure, { code }),
            )
            if (result.state === 'accepted') return
            if (result.state === 'refused') return yield* transportError('ApprovalUnavailable', 'The workspace refused this confirmation.')
            yield* Effect.sleep('2 seconds')
          }
        }),
      ).pipe(
        Effect.timeout('90 seconds'),
        Effect.mapError(() =>
          transportError('ApprovalUnavailable', 'The security-key confirmation did not go through. Reopen the request.'),
        ),
      )
      return { url: url.href, wait }
    }).pipe(Effect.mapError(() => transportError('ApprovalUnavailable', 'This workspace could not open a security-key confirmation.'))),
  )

/** A workspace reached through Althar's relay: by one of its relay names, dialled at that name's nodes. */
export interface RelayRoute {
  readonly name: string
  readonly dial: WorkspaceDial
}

/**
 * A connection to a workspace's API, at its origin, or through its relay: the relay's name its origin, dialled at its nodes,
 * and the certificate checked for the workspace's own name, the one it was paired at.
 */
export const openHttpsConnection = (target: HttpsWorkspaceTarget, sign: Parameters<typeof deviceProof>[1], relay?: RelayRoute) =>
  Effect.gen(function* () {
    const routed =
      relay === undefined
        ? { target, dial: undefined }
        : {
            target: { ...target, origin: `https://${relay.name}` },
            dial: { ...relay.dial, workspaceName: new URL(httpsOrigin(target.origin)).hostname },
          }
    const { origin, agent, authorization } = yield* deviceProof(routed.target, sign, routed.dial)
    const opened = yield* Effect.acquireRelease(
      Effect.tryPromise({
        try: (signal) =>
          new Promise<{ socket: WebSocket; port: ReturnType<typeof webSocketPort> }>((resolve, reject) => {
            const socket = new WebSocket(`${origin.replace(/^https:/, 'wss:')}/v1/api`, {
              agent,
              followRedirects: false,
              perMessageDeflate: false,
              maxPayload: MAX_SOCKET_FRAME + 4,
              handshakeTimeout: 10_000,
              headers: { authorization },
            })
            const abort = () => {
              socket.terminate()
              reject(new Error('Connection cancelled'))
            }
            signal.addEventListener('abort', abort, { once: true })
            socket.once('error', reject)
            socket.once('open', () => {
              signal.removeEventListener('abort', abort)
              const port = webSocketPort(socket)
              port.setFrameLimit(AUTH_FRAME_LIMIT)
              resolve({ socket, port })
            })
            socket.once('close', () => {
              signal.removeEventListener('abort', abort)
              reject(new Error('Connection closed'))
            })
          }),
        catch: () =>
          transportError(
            'AuthenticationFailed',
            'The workspace refused this device connection. Check its certificate or pair the device again.',
          ),
      }),
      (opened) => Effect.sync(() => opened.socket.terminate()),
    )
    const { port, socket } = opened
    yield* webSocketHeartbeat(socket)
    const ready = yield* readFrame(port).pipe(
      Effect.flatMap(Schema.decodeUnknownEffect(Authenticated)),
      Effect.timeout('10 seconds'),
      Effect.mapError(() => transportError('AuthenticationFailed', 'The workspace did not confirm the authenticated device.')),
    )
    const identity = ready.identity
    if (identity.workspaceId !== target.workspaceId || identity.deviceId !== target.deviceId || identity.role !== 'socket')
      return yield* transportError('AuthenticationFailed', 'The workspace returned an unexpected identity or authority.')
    if (ready.apiVersion !== API_VERSION) return yield* transportError('ApiVersionMismatch', workspaceVersionWords(ready.apiVersion))
    port.setFrameLimit(MAX_SOCKET_FRAME)
    return { port, identity }
  })

/** Owned, clock-driven keepalive on each endpoint; a half-open peer cannot retain a connection indefinitely. */
export const webSocketHeartbeat = (socket: WorkspaceWebSocket) =>
  Effect.gen(function* () {
    let alive = true
    const pong = () => {
      alive = true
    }
    yield* Effect.acquireRelease(
      Effect.sync(() => socket.on('pong', pong)),
      () => Effect.sync(() => socket.off('pong', pong)),
    )
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          yield* Effect.sleep('30 seconds')
          yield* Effect.sync(() => {
            if (socket.readyState !== WebSocket.OPEN) return
            if (!alive) {
              socket.terminate()
              return
            }
            alive = false
            try {
              socket.ping()
            } catch {
              socket.terminate()
            }
          })
        }),
      ),
    )
  })

/** How long a workspace's own address has to answer before its relay names are tried, where it has some. */
const OWN_ADDRESS_FIRST = '4 seconds'

/**
 * A connection to a workspace paired by its code: at its own address first, then, where that doesn't answer in a few seconds,
 * through Althar's relay by each of its relay names in turn (apps/relay/PROTOCOL.md, sections 1 and 9): TCP to the
 * region's nodes, the workspace's own name only in TLS and Host. Every route ends at the key this device pinned pairing, so
 * none is a downgrade: the relay is only another road.
 */
export const openWorkspaceConnection = (
  target: HttpsWorkspaceTarget,
  sign: Parameters<typeof deviceProof>[1],
  /** Where a relay name's nodes are: its region's, by DNS, on 443; a test's relay elsewhere. */
  nodes: (name: string) => WorkspaceDial = (name) => ({ host: name.slice(name.indexOf('.') + 1), port: 443 }),
) => {
  const relays = target.relays ?? []
  const direct = openHttpsConnection(target, sign)
  if (relays.length === 0) return direct
  const through = (name: string) => openHttpsConnection(target, sign, { name, dial: nodes(name) })
  return relays.reduce(
    (tried, name) => Effect.catch(tried, () => through(name)),
    direct.pipe(
      Effect.timeoutOrElse({
        duration: OWN_ADDRESS_FIRST,
        orElse: () => Effect.fail(transportError('HostUnavailable', 'The workspace didn’t answer at its own address.')),
      }),
    ),
  )
}
