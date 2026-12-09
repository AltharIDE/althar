import { constants } from 'node:fs'
import * as fs from 'node:fs/promises'
import { isAbsolute, join } from 'node:path'

import { API_VERSION, WorkspaceId, workspaceVersionWords } from '@althar/contracts'
import { Effect, Schema } from 'effect'

import { TransportError, transportError } from '../stream/errors'

/**
 * A profile's endpoint.json, read by a client of any release to learn the API version it serves: the workspace's id keeps
 * the key `homeId` it had in protocol 1.
 */
export const LocalApiEndpoint = Schema.Struct({
  protocol: Schema.Literal(1),
  workspaceId: WorkspaceId,
  apiVersion: Schema.Int,
  address: Schema.String,
  secret: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)),
  /** Direct pairing settings active on this socket's host process, where configured. */
  networkFingerprint: Schema.optional(Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/))),
}).pipe(Schema.encodeKeys({ workspaceId: 'homeId' }))
export type LocalApiEndpoint = typeof LocalApiEndpoint.Type
const unsafe = () =>
  transportError('UnsafeEndpoint', 'The private API descriptor is missing or unsafe. Check the profile and host service.')
/** What nothing listening on a profile says, with this computer's section of Settings as the desktop names it on each system. */
export const notListeningWords = (platform: string) =>
  `Althar isn’t open on this profile, or doesn’t let the command line in. Open Althar, and if it’s open, turn on Let the command line reach Althar in Settings › Work on ${platform === 'darwin' ? 'this Mac' : platform === 'win32' ? 'this PC' : 'this computer'}. On a server, start the workspace’s service.`
/**
 * Nothing listens on the profile: Althar isn't open on it or doesn't let the command line in, or a workspace's service is
 * stopped. No descriptor says so, as does one a crashed launch left, whose socket is gone; each keeps the reason it was
 * refused with before, as the stdio bridge sends it on the wire.
 */
export const notListening = (reason: 'UnsafeEndpoint' | 'HostUnavailable') =>
  transportError(reason, notListeningWords(process.platform), 'not_listening')
const missing = (error: unknown) => typeof error === 'object' && error !== null && 'code' in error && error.code === 'ENOENT'
export const readLocalEndpoint = (profile: string, expectedHome?: string) =>
  Effect.tryPromise({
    try: async () => {
      if (!isAbsolute(profile) || profile.includes('\0')) throw unsafe()
      for (const [directory, mask] of [
        [profile, 0o022],
        [join(profile, 'api'), 0o077],
      ] as const) {
        // A profile that isn't there is one mistyped, not one nothing listens on.
        const stat = await fs.lstat(directory).catch((error: unknown) => {
          throw directory === profile ? unsafe() : error
        })
        if (
          !stat.isDirectory() ||
          stat.isSymbolicLink() ||
          (process.platform !== 'win32' && (stat.mode & mask) !== 0) ||
          (process.getuid !== undefined && stat.uid !== process.getuid())
        )
          throw unsafe()
      }
      const handle = await fs.open(join(profile, 'api/endpoint.json'), constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
      let bytes: Buffer
      try {
        const stat = await handle.stat()
        if (
          !stat.isFile() ||
          stat.nlink !== 1 ||
          stat.size > 16_384 ||
          (process.platform !== 'win32' && (stat.mode & 0o077) !== 0) ||
          (process.getuid !== undefined && stat.uid !== process.getuid())
        )
          throw unsafe()
        const buffer = Buffer.alloc(16_385)
        const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0)
        if (bytesRead > 16_384) throw unsafe()
        bytes = buffer.subarray(0, bytesRead)
      } finally {
        await handle.close()
      }
      const endpoint = Schema.decodeUnknownSync(LocalApiEndpoint)(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)))
      if (!isAbsolute(endpoint.address) || endpoint.address.includes('\0')) throw unsafe()
      if (endpoint.apiVersion !== API_VERSION) throw transportError('ApiVersionMismatch', workspaceVersionWords(endpoint.apiVersion))
      if (expectedHome !== undefined && endpoint.workspaceId !== expectedHome)
        throw transportError(
          'HomeMismatch',
          'This profile belongs to a different Althar workspace. Check its identity before reconnecting.',
        )
      return endpoint
    },
    catch: (error) => (error instanceof TransportError ? error : missing(error) ? notListening('UnsafeEndpoint') : unsafe()),
  })
