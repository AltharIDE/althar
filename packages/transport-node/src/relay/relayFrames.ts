import { createPrivateKey, createPublicKey, type KeyObject, sign } from 'node:crypto'

import { Schema } from 'effect'

import { isStrongKey } from './ed25519'

/*
 * What a workspace's link and the relay say to each other outside HTTP/2
 * (apps/relay/PROTOCOL.md, sections 3.1 to 3.4): the hello and its answer
 * before HTTP/2 starts, and the messages on the control stream after. Each is
 * a frame: a four-byte big-endian length, then that much UTF-8 JSON, at most
 * 64 KiB. Everything read here comes from the relay, and is checked as a
 * stranger's would be.
 */

export const RELAY_FRAME_LIMIT = 65_536
/** What a link sends first, before its hello. */
export const RELAY_PREAMBLE = Buffer.from('ALTHAR-LINK/1\n', 'ascii')
export const RELAY_LINK_ALPN = 'althar-link/1'
/** The keying material a link's proof signs, exported from its TLS session (RFC 8446 §7.5). */
export const RELAY_EXPORTER_LABEL = 'EXPORTER-althar-relay-link'
export const RELAY_PROOF_DOMAIN = 'althar.relay-link.v1\n'

export class RelayFrameError extends Error {}

export const relayFrame = (message: { readonly type: string } & Readonly<Record<string, unknown>>): Buffer => {
  const body = Buffer.from(JSON.stringify(message), 'utf8')
  if (body.length > RELAY_FRAME_LIMIT) throw new RelayFrameError('A relay frame is too long')
  const header = Buffer.alloc(4)
  header.writeUInt32BE(body.length)
  return Buffer.concat([header, body])
}

/** A frame's body as JSON: strict UTF-8, and an object with a type, or it isn't a frame. */
export const relayMessage = (body: Uint8Array): { readonly type: string } & Readonly<Record<string, unknown>> => {
  let value: unknown
  try {
    value = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(body))
  } catch {
    throw new RelayFrameError('A relay frame is not JSON')
  }
  const message = Schema.decodeUnknownOption(Schema.Record(Schema.String, Schema.Unknown))(value)
  if (message._tag === 'None' || Array.isArray(value) || typeof message.value.type !== 'string')
    throw new RelayFrameError('A relay frame has no type')
  return { ...message.value, type: message.value.type }
}

/**
 * Reads frames from a stream's chunks as they come, however they are split.
 * One frame's bytes are held at a time, allocated once at its length, so a
 * peer can neither grow memory past a frame nor make it allocate per byte.
 */
export const relayFrameReader = () => {
  const header = Buffer.alloc(4)
  let headerAt = 0
  let body: Buffer | undefined
  let received = 0
  return (chunk: Uint8Array): ReadonlyArray<{ readonly type: string } & Readonly<Record<string, unknown>>> => {
    const frames: Array<{ readonly type: string } & Readonly<Record<string, unknown>>> = []
    let at = 0
    while (at < chunk.length) {
      if (body === undefined) {
        const take = Math.min(4 - headerAt, chunk.length - at)
        header.set(chunk.subarray(at, at + take), headerAt)
        headerAt += take
        at += take
        if (headerAt < 4) break
        const length = header.readUInt32BE(0)
        if (length === 0 || length > RELAY_FRAME_LIMIT) throw new RelayFrameError('A relay frame has an invalid length')
        body = Buffer.allocUnsafe(length)
        received = 0
      }
      const take = Math.min(body.length - received, chunk.length - at)
      body.set(chunk.subarray(at, at + take), received)
      received += take
      at += take
      if (received < body.length) break
      frames.push(relayMessage(body))
      body = undefined
      headerAt = 0
    }
    return frames
  }
}

const Reason = Schema.String.check(Schema.isPattern(/^[a-z_]{1,32}$/))

/** The relay's answer to a hello. */
export const RelayWelcome = Schema.Struct({
  type: Schema.Literal('welcome'),
  protocol: Schema.Literal(1),
  link: Schema.String.check(Schema.isPattern(/^lnk_[0-9a-f]{32}$/)),
  node: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9._-]{1,64}$/)),
  pingSeconds: Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 300 })),
})
export type RelayWelcome = typeof RelayWelcome.Type
export const RelayRefused = Schema.Struct({ type: Schema.Literal('refused'), reason: Reason })
export const RelayAnswer = Schema.Union([RelayWelcome, RelayRefused])

/** What the relay says on the control stream. A type the workspace doesn't know is ignored, so either side can add some. */
/** An instant as the protocol writes every one (PROTOCOL.md 3.1): UTC, to the millisecond at most. Anything else is malformed. */
const Instant = Schema.String.check(Schema.isPattern(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{3})?Z$/))
export const RelayExpiring = Schema.Struct({ type: Schema.Literal('expiring'), notAfter: Instant })
export const RelayDraining = Schema.Struct({ type: Schema.Literal('draining') })
/** The newer link's epoch, told and never relied on: a displaced without it is still one. */
export const RelayDisplaced = Schema.Struct({ type: Schema.Literal('displaced'), at: Schema.optional(Instant) })

const KnownRefusal = Schema.Literals(['protocol', 'pass', 'expired', 'revoked', 'region', 'proof', 'trust', 'busy'])
/** Why the relay turned a link away (PROTOCOL.md 3.2); `other` for a reason this workspace doesn't know yet. */
export type RelayRefusal = typeof KnownRefusal.Type | 'other'
export const relayRefusal = (reason: string): RelayRefusal => {
  const known = Schema.decodeUnknownOption(KnownRefusal)(reason)
  return known._tag === 'Some' ? known.value : 'other'
}

/** A workspace's relay key, from the raw 32 bytes of its Ed25519 private key; the caller clears its copy. */
export interface RelayKey {
  readonly privateKey: KeyObject
  /** Its public half, as a pass names it: unpadded base64url of the raw 32 bytes. */
  readonly publicKey: string
}

const PKCS8_ED25519 = Buffer.from('302e020100300506032b657004220420', 'hex')

export const relayKey = (seed: Uint8Array): RelayKey => {
  if (seed.length !== 32) throw new RelayFrameError('A relay key is 32 bytes')
  const der = Buffer.concat([PKCS8_ED25519, seed])
  try {
    const privateKey = createPrivateKey({ key: der, format: 'der', type: 'pkcs8' })
    const publicKey = createPublicKey(privateKey).export({ format: 'der', type: 'spki' }).subarray(-32).toString('base64url')
    // A seed's own key is never of small order but by a chance too small to count; a key that proves nothing is refused anyway.
    if (!isStrongKey(publicKey)) throw new RelayFrameError('This relay key is weak')
    return { privateKey, publicKey }
  } finally {
    der.fill(0)
  }
}

/** The proof a hello carries: the relay key's signature over the TLS session's own keying material, so it is good on no other connection. */
export const relayLinkProof = (exporter: Uint8Array, key: RelayKey): string =>
  sign(null, Buffer.concat([Buffer.from(RELAY_PROOF_DOMAIN, 'utf8'), exporter]), key.privateKey).toString('base64url')
