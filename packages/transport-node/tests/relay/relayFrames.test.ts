import { readFileSync } from 'node:fs'

import { Schema } from 'effect'
import { describe, expect, it } from 'vitest'

import {
  RELAY_FRAME_LIMIT,
  RELAY_PROOF_DOMAIN,
  RelayAnswer,
  RelayDisplaced,
  relayFrame,
  relayFrameReader,
  relayKey,
  relayLinkProof,
  relayRefusal,
} from '../../src/relay/relayFrames'
import { isStrongKey } from '../../src/relay/ed25519'
import { relayBackoff } from '../../src/relay/relayLink'

/** The vectors the relay, the workspace and Althar Cloud are all tested against (apps/relay/PROTOCOL.md). */
const vectors = Schema.decodeUnknownSync(
  Schema.Struct({
    keys: Schema.Struct({ home: Schema.Struct({ seed: Schema.String, publicKey: Schema.String }) }),
    linkProof: Schema.Struct({ exporterLabel: Schema.String, exporter: Schema.String, signingInput: Schema.String, proof: Schema.String }),
  }),
)(JSON.parse(readFileSync(new URL('../../../../apps/relay/testdata/vectors.json', import.meta.url), 'utf8')))

const framed = (body: string | Buffer) => {
  const bytes = typeof body === 'string' ? Buffer.from(body, 'utf8') : body
  const header = Buffer.alloc(4)
  header.writeUInt32BE(bytes.length)
  return Buffer.concat([header, bytes])
}

describe('the link’s proof', () => {
  it('signs the vectors’ exporter with the vectors’ home key to their proof, byte for byte', () => {
    const key = relayKey(Buffer.from(vectors.keys.home.seed, 'base64url'))
    expect(key.publicKey).toBe(vectors.keys.home.publicKey)
    const exporter = Buffer.from(vectors.linkProof.exporter, 'base64url')
    expect(Buffer.concat([Buffer.from(RELAY_PROOF_DOMAIN), exporter]).toString('base64url')).toBe(vectors.linkProof.signingInput)
    expect(relayLinkProof(exporter, key)).toBe(vectors.linkProof.proof)
  })

  it('takes a key of exactly 32 bytes', () => {
    expect(() => relayKey(Buffer.alloc(31))).toThrow()
    expect(() => relayKey(Buffer.alloc(33))).toThrow()
  })
})

describe('relay keys', () => {
  it('takes a key on the curve and not of small order, and nothing else', () => {
    expect(isStrongKey(vectors.keys.home.publicKey)).toBe(true)
    for (const weak of [
      // The identity, the point of order 2, those of order 4, and two of order 8.
      '0100000000000000000000000000000000000000000000000000000000000000',
      'ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f',
      '0000000000000000000000000000000000000000000000000000000000000000',
      '0000000000000000000000000000000000000000000000000000000000000080',
      '26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05',
      'c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a',
      // Not a point at all, and y past the field.
      '0200000000000000000000000000000000000000000000000000000000000000',
      'edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f',
    ])
      expect(isStrongKey(Buffer.from(weak, 'hex').toString('base64url')), weak).toBe(false)
    expect(isStrongKey('short')).toBe(false)
    // The same bytes written another way are not the key.
    expect(isStrongKey(`${vectors.keys.home.publicKey.slice(0, 42)}N`)).toBe(false)
  })
})

describe('frames', () => {
  it('writes a length, then the message as JSON', () => {
    const frame = relayFrame({ type: 'pass', pass: { v: 1 } })
    expect(frame.readUInt32BE(0)).toBe(frame.length - 4)
    expect(JSON.parse(frame.subarray(4).toString('utf8'))).toEqual({ type: 'pass', pass: { v: 1 } })
    expect(() => relayFrame({ type: 'pass', pass: 'x'.repeat(RELAY_FRAME_LIMIT) })).toThrow()
  })

  it('reads frames however the stream splits them, a byte at a time or two in one chunk', () => {
    const two = Buffer.concat([relayFrame({ type: 'draining' }), relayFrame({ type: 'expiring', notAfter: '2026-11-30T14:20:00Z' })])
    const read = relayFrameReader()
    const seen = Array.from(two).flatMap((byte) => read(Buffer.from([byte])))
    expect(seen).toEqual([{ type: 'draining' }, { type: 'expiring', notAfter: '2026-11-30T14:20:00Z' }])
    expect(relayFrameReader()(two)).toEqual(seen)
    // A frame of exactly the limit is still a frame.
    const largest = `{"type":"x","pad":"${'p'.repeat(RELAY_FRAME_LIMIT - 21)}"}`
    expect(Buffer.byteLength(largest)).toBe(RELAY_FRAME_LIMIT)
    expect(relayFrameReader()(framed(largest))).toHaveLength(1)
  })

  it('refuses a frame of no length or over the limit before it holds its bytes', () => {
    expect(() => relayFrameReader()(framed(''))).toThrow()
    const header = Buffer.alloc(4)
    header.writeUInt32BE(RELAY_FRAME_LIMIT + 1)
    expect(() => relayFrameReader()(header)).toThrow()
  })

  it('refuses what isn’t a message: not JSON, not UTF-8, not an object, or no type', () => {
    for (const body of ['{', '[{"type":"x"}]', '"draining"', 'null', '{"type":7}', '{}'])
      expect(() => relayFrameReader()(framed(body)), body).toThrow()
    expect(() => relayFrameReader()(framed(Buffer.from([0x7b, 0xff, 0x7d])))).toThrow()
  })

  it('reads the relay’s answer strictly, and refusal reasons it doesn’t know as other', () => {
    const welcome = { type: 'welcome', protocol: 1, link: `lnk_${'a'.repeat(32)}`, node: 'eu-2', pingSeconds: 15 }
    expect(Schema.decodeUnknownSync(RelayAnswer)(welcome)).toEqual(welcome)
    // Fields it doesn't know are a later relay's, and left alone.
    expect(Schema.decodeUnknownSync(RelayAnswer)({ ...welcome, region: 'eu' })).toEqual(welcome)
    for (const wrong of [
      { protocol: 2 },
      { link: 'lnk_x' },
      { node: 'eu 2' },
      { pingSeconds: 0 },
      { pingSeconds: 1.5 },
      { pingSeconds: 301 },
    ])
      expect(() => Schema.decodeUnknownSync(RelayAnswer)({ ...welcome, ...wrong })).toThrow()
    expect(Schema.decodeUnknownSync(RelayAnswer)({ type: 'refused', reason: 'busy' })).toEqual({ type: 'refused', reason: 'busy' })
    expect(relayRefusal('revoked')).toBe('revoked')
    expect(relayRefusal('something_new')).toBe('other')
    expect(Schema.decodeUnknownSync(RelayDisplaced)({ type: 'displaced', at: '2026-11-30T14:20:00.000Z' }).at).toBe(
      '2026-11-30T14:20:00.000Z',
    )
    // Instants in the protocol's one form only (PROTOCOL.md 3.1).
    for (const at of [1764512400000, '2026-11-30 14:20:00Z', '2026-11-30T14:20:00.5Z', '2026-11-30T14:20:00+00:00'])
      expect(() => Schema.decodeUnknownSync(RelayDisplaced)({ type: 'displaced', at })).toThrow()
    expect(Schema.decodeUnknownSync(RelayDisplaced)({ type: 'displaced' }).at).toBeUndefined()
  })
})

describe('backoff', () => {
  it('waits anywhere up to 1 s first, doubling each time to at most 60 s', () => {
    const most = 1 - Number.EPSILON
    expect([0, 1, 2, 3, 4, 5, 6, 7, 50].map((attempt) => relayBackoff(attempt, most))).toEqual([
      999, 1999, 3999, 7999, 15999, 31999, 59999, 59999, 59999,
    ])
    expect(relayBackoff(3, 0)).toBe(0)
    expect(relayBackoff(1, 0.5)).toBe(1000)
    expect(relayBackoff(-1, 0.5)).toBe(500)
  })
})
