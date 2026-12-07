import { createConnection } from 'node:net'

import { ApiError } from '@althar/contracts'
import { Effect } from 'effect'

import { socketPort, type SocketPort } from './socketPort'

/** Nothing listens at the address: the socket is gone, as a missing Windows pipe is too, or nothing takes a connection on it. */
const gone = (error: unknown) =>
  typeof error === 'object' && error !== null && 'code' in error && (error.code === 'ENOENT' || error.code === 'ECONNREFUSED')
const unavailable = (error: unknown) =>
  new ApiError({
    reason: 'SocketUnavailable',
    message: 'Althar could not open its private API connection.',
    ...(gone(error) ? { why: 'not_listening' } : {}),
  })

/** Opens a transport owned by the caller's scope. SSH forwarding can supply the same private-socket address shape. */
export const openApiSocket = (address: string) =>
  Effect.acquireRelease(
    Effect.tryPromise({
      try: (signal) =>
        new Promise<SocketPort>((resolve, reject) => {
          const socket = createConnection({ path: address, signal })
          socket.once('error', reject)
          socket.once('connect', () => {
            const port = socketPort(socket)
            socket.off('error', reject)
            resolve(port)
          })
        }),
      catch: unavailable,
    }),
    (port) => Effect.sync(() => port.close()),
  )
