import { createHash, timingSafeEqual, X509Certificate } from 'node:crypto'
import { Agent, request } from 'node:https'
import { checkServerIdentity, getCACertificates } from 'node:tls'

import { Clock, Effect, Schema } from 'effect'
import { HomeTlsTrust, TLS_CERTIFICATE_MAX_BYTES } from '@althar/contracts'

import { transportError } from '../stream/errors'

export const httpsOrigin = (given: string): string => {
  try {
    if (
      given.length > 2048 ||
      /\s/u.test(given) ||
      Array.from(given).some((character) => character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127)
    )
      throw new Error('Invalid origin')
    const url = new URL(given)
    if (
      url.protocol !== 'https:' ||
      url.username !== '' ||
      url.password !== '' ||
      url.pathname !== '/' ||
      url.search !== '' ||
      url.hash !== ''
    )
      throw new Error('Invalid origin')
    return url.origin
  } catch {
    throw transportError('InvalidConnection', 'Use an HTTPS workspace address without a path, credentials or query.')
  }
}

const keyPinOf = (certificate: X509Certificate) =>
  createHash('sha256')
    .update(certificate.publicKey.export({ format: 'der', type: 'spki' }))
    .digest()

export const tlsPublicKeyPin = (certificate: string | Buffer): string => keyPinOf(new X509Certificate(certificate)).toString('hex')

/** A certificate a code or a saved connection carries, base64url DER, read whole. */
const certificateIn = (given: string) => {
  const bytes = Buffer.from(given, 'base64url')
  if (bytes.length > TLS_CERTIFICATE_MAX_BYTES || bytes.toString('base64url') !== given) throw new Error('Invalid workspace certificate')
  const certificate = new X509Certificate(bytes)
  if (!certificate.raw.equals(bytes)) throw new Error('Invalid workspace certificate')
  return certificate
}

/** What a client trusts a workspace by: the roots its chain must end at, and its server key's pin. */
interface PairedTrust {
  readonly roots: ReadonlyArray<string>
  /** Whether the paired certificate itself is a root, as where the workspace has no authority, and its chain may end there. */
  readonly partial: boolean
  readonly pin: Buffer
}

/**
 * How a client trusts a workspace, from its pairing code or a saved connection. Where the code carries the workspace's own
 * authority, that authority alone is the root: a certificate it makes again for the same key, as the workspace does before
 * one ends, still connects. Where it carries none, the certificate it was paired with is a root beside the public ones,
 * as for a client released before: a workspace's self-signed certificate at a .local name, or an operator's own.
 */
export const pairedTrust = (given: HomeTlsTrust): PairedTrust => {
  const trust = Schema.decodeUnknownSync(HomeTlsTrust)(given)
  const certificate = certificateIn(trust.tlsCertificate)
  const pin = Buffer.from(trust.tlsKeyPin, 'hex')
  if (!timingSafeEqual(keyPinOf(certificate), pin)) throw new Error('The workspace certificate does not match its key pin')
  if (trust.tlsAuthority === undefined) return { roots: [...getCACertificates('default'), certificate.toString()], partial: true, pin }
  const authority = certificateIn(trust.tlsAuthority)
  if (!authority.ca || !certificate.checkIssued(authority) || !certificate.verify(authority.publicKey))
    throw new Error('The workspace certificate is not its authority’s')
  return { roots: [authority.toString()], partial: false, pin }
}

/**
 * Where a client dials when that isn't the origin's own address: its relay
 * region's, for a workspace reached through Althar's relay. TLS and Host still
 * name the origin, the workspace's relay name; the certificate is checked for the
 * workspace's own name, the one it was paired at (`workspaceName`), and the pin.
 */
export interface WorkspaceDial {
  readonly host: string
  readonly port: number
  /** The name the workspace's certificate is checked for, where the origin's isn't it: the host it was paired at. */
  readonly workspaceName?: string
}

/** Node's own connection, with its TLS options and the origin's server name, to another address. */
const dialing = (agent: Agent, dial: WorkspaceDial | undefined) => {
  if (dial === undefined) return agent
  const connection = agent.createConnection.bind(agent)
  agent.createConnection = (options, made) => connection({ ...options, host: dial.host, port: dial.port }, made)
  return agent
}

/** A URL's host as a certificate names it: an IPv6 address without its brackets. */
const bare = (host: string) => host.replace(/^\[(.*)\]$/, '$1')

/**
 * The operator supplies the roots and the key pin in the pairing code; without one, the workspace's certificate is a public
 * authority's. Node verifies the chain to those roots and its dates, then this checks the name and the pin, before any
 * HTTP byte is sent.
 */
export const workspaceHttpsAgent = (origin: string, trust?: HomeTlsTrust, dial?: WorkspaceDial) =>
  Effect.acquireRelease(
    Effect.gen(function* () {
      const checked = yield* Effect.try({
        try: () => httpsOrigin(origin),
        catch: () => transportError('InvalidConnection', 'Use an HTTPS workspace address.'),
      })
      const options = { keepAlive: false, maxSockets: 4, maxTotalSockets: 4, minVersion: 'TLSv1.2', rejectUnauthorized: true } as const
      if (trust === undefined) return dialing(new Agent(options), dial)
      const clock = yield* Clock.Clock
      const paired = yield* Effect.try({
        try: () => pairedTrust(trust),
        catch: () => transportError('InvalidConnection', 'This workspace certificate or pin is invalid. Pair the workspace again.'),
      })
      // Its own name, whatever TLS names: through the relay, the relay's name routes the connection and the certificate
      // still names the workspace.
      const name = bare(dial?.workspaceName ?? new URL(checked).hostname)
      const agent = new Agent({
        ...options,
        ca: [...paired.roots],
        allowPartialTrustChain: paired.partial,
        // No session is resumed: a resumed one shows no certificate to check the pin against.
        maxCachedSessions: 0,
        // Node verifies the chain before calling this check, and sends no HTTP bytes on failure.
        checkServerIdentity: (_servername, peer) => {
          const misnamed = checkServerIdentity(name, peer)
          if (misnamed !== undefined) return misnamed
          try {
            const leaf = new X509Certificate(peer.raw)
            const now = clock.currentTimeMillisUnsafe()
            if (Date.parse(leaf.validFrom) <= now && Date.parse(leaf.validTo) > now && timingSafeEqual(keyPinOf(leaf), paired.pin))
              return undefined
          } catch {
            // An unreadable peer certificate cannot authenticate the workspace.
          }
          return new Error('The workspace certificate does not match this pairing.')
        },
      })
      return dialing(agent, dial)
    }),
    (agent) => Effect.sync(() => agent.destroy()),
  )

/** Small bootstrap messages only. RPC uses the separately bounded persistent stream. Redirects are never followed. */
export const httpsJson = (origin: string, path: string, agent: Agent, body?: unknown, authorization?: string) =>
  Effect.tryPromise({
    try: (signal) =>
      new Promise<unknown>((resolve, reject) => {
        const bytes = body === undefined ? undefined : Buffer.from(JSON.stringify(body))
        if (bytes !== undefined && bytes.length > 16 * 1024) return reject(new Error('Oversized request'))
        const req = request(
          new URL(path, httpsOrigin(origin)),
          {
            agent,
            signal,
            method: body === undefined ? 'GET' : 'POST',
            headers: {
              accept: 'application/json',
              ...(bytes === undefined ? {} : { 'content-type': 'application/json', 'content-length': bytes.length }),
              ...(authorization === undefined ? {} : { authorization }),
            },
          },
          (response) => {
            const chunks: Buffer[] = []
            let total = 0
            response.on('data', (chunk: Buffer) => {
              total += chunk.length
              if (total > 16 * 1024) {
                response.destroy()
                req.destroy()
                reject(new Error('Oversized response'))
                return
              }
              chunks.push(chunk)
            })
            response.once('error', reject)
            response.once('aborted', () => reject(new Error('Interrupted response')))
            response.once('end', () => {
              try {
                if (response.statusCode !== 200 || response.headers['content-type']?.split(';')[0] !== 'application/json')
                  throw new Error('Rejected request')
                resolve(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks, total))))
              } catch {
                reject(new Error('Invalid workspace response'))
              }
            })
          },
        )
        req.once('error', reject)
        req.end(bytes)
      }),
    catch: () =>
      transportError(
        'HostUnavailable',
        'The workspace did not accept this secure request. Check its address, certificate and pairing code.',
      ),
  }).pipe(
    Effect.timeoutOrElse({
      duration: '10 seconds',
      orElse: () => Effect.fail(transportError('HostUnavailable', 'The workspace did not answer in time.')),
    }),
  )
