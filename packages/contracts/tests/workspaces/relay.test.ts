import { readFileSync } from 'node:fs'

import { Schema } from 'effect'
import { describe, expect, it } from 'vitest'

import { ConnectionInfo } from '../../src/workspaces/identities'
import { PairingCode } from '../../src/workspaces/pairing'
import {
  RELAY_DOMAIN,
  RelayHomeName,
  RelayNames,
  readRelayName,
  relayHomeName,
  relayLinkName,
  relayNamesOf,
  relayWorkerName,
  relayWorkerNamesOf,
  RelayWorkerName,
  relayRegionHost,
} from '../../src/workspaces/relayNames'
import { canonicalJson, checkRelayPass, readRelayPass, relayPassSigningInput } from '../../src/workspaces/relayPass'

/** The vectors the relay, the workspace and Althar Cloud are all tested against (apps/relay/PROTOCOL.md). */
const vectors: unknown = JSON.parse(readFileSync(new URL('../../../../apps/relay/testdata/vectors.json', import.meta.url), 'utf8'))
const Vectors = Schema.Struct({
  keys: Schema.Struct({ home: Schema.Struct({ publicKey: Schema.String }) }),
  canonical: Schema.Struct({ input: Schema.Unknown, output: Schema.String }),
  pass: Schema.Struct({
    signed: Schema.Unknown,
    signingInput: Schema.String,
    validAt: Schema.String,
    notYetValidAt: Schema.String,
    expiredAt: Schema.String,
    tampered: Schema.Unknown,
  }),
  bundle: Schema.Struct({ signed: Schema.Struct({ bundle: Schema.Unknown }), signingInput: Schema.String }),
  names: Schema.Struct({
    domain: Schema.String,
    valid: Schema.Array(
      Schema.Struct({
        name: Schema.String,
        kind: Schema.Literals(['home', 'link']),
        region: Schema.String,
        home: Schema.optional(Schema.String),
      }),
    ),
    invalid: Schema.Array(Schema.String),
  }),
})
const given = Schema.decodeUnknownSync(Vectors)(vectors)
// The signed pass as the vectors hold it, raw: what a workspace loads and sends on.
const signedPass = given.pass.signed
const pass = Schema.decodeUnknownSync(
  Schema.Struct({ pass: Schema.Struct({ home: Schema.String, issuedAt: Schema.String, notAfter: Schema.String }) }),
)(signedPass).pass
const home = pass.home
const expected = (at: string) => ({ home, key: given.keys.home.publicKey, now: Date.parse(at) })

describe('canonical JSON', () => {
  it('sorts keys by UTF-16 code unit at every depth and writes values as JSON.stringify does', () => {
    expect(canonicalJson(given.canonical.input)).toBe(given.canonical.output)
  })

  it('gives the bytes the cloud signs a pass and the root signs a trust bundle over', () => {
    expect(relayPassSigningInput(Schema.decodeUnknownSync(Schema.Struct({ pass: Schema.Unknown }))(signedPass).pass)).toBe(
      given.pass.signingInput,
    )
    expect(`althar.relay-trust.v1\n${canonicalJson(given.bundle.signed.bundle)}`).toBe(given.bundle.signingInput)
  })

  it('leaves out a key whose value is undefined, as JSON.stringify does', () => {
    expect(canonicalJson({ b: undefined, a: [null, 'x'] })).toBe('{"a":[null,"x"]}')
  })
})

describe('a workspace checks its relay pass before linking', () => {
  it('takes the vectors’ pass while it lasts, and one not started yet, which the link waits for', () => {
    const now = checkRelayPass(signedPass, expected(given.pass.validAt))
    expect(now.ok).toBe(true)
    expect(now.ok && now.signed.pass.regions).toEqual(['eu', 'na'])
    expect(now.ok && now.notAfter).toBe(Date.parse(pass.notAfter))
    expect(now.ok && now.issuedAt).toBe(Date.parse(pass.issuedAt))
    expect(checkRelayPass(signedPass, expected(given.pass.notYetValidAt)).ok).toBe(true)
  })

  it('refuses it from the moment it ends, though it still reads, as a link waiting for its renewal reads it', () => {
    expect(checkRelayPass(signedPass, expected(given.pass.expiredAt))).toEqual({ ok: false, reason: 'expired' })
    expect(checkRelayPass(signedPass, expected(pass.notAfter))).toEqual({ ok: false, reason: 'expired' })
    expect(checkRelayPass(signedPass, { ...expected(pass.notAfter), now: Date.parse(pass.notAfter) - 1 }).ok).toBe(true)
    expect(readRelayPass(signedPass, expected(given.pass.expiredAt)).ok).toBe(true)
  })

  it('refuses a pass for another workspace or another key', () => {
    expect(checkRelayPass(signedPass, { ...expected(given.pass.validAt), home: `home_${'1'.repeat(32)}` })).toEqual({
      ok: false,
      reason: 'other_workspace',
    })
    expect(checkRelayPass(signedPass, { ...expected(given.pass.validAt), key: 'A'.repeat(43) })).toEqual({ ok: false, reason: 'other_key' })
  })

  it('refuses what isn’t a pass: a wrong shape, a repeated region, a window that ends before it starts', () => {
    const valid = Schema.decodeUnknownSync(
      Schema.Struct({ pass: Schema.Record(Schema.String, Schema.Unknown), kid: Schema.String, sig: Schema.String }),
    )(signedPass)
    const altered = (pass: Record<string, unknown>) =>
      checkRelayPass({ ...valid, pass: { ...valid.pass, ...pass } }, expected(given.pass.validAt))
    for (const pass of [
      { v: 2 },
      { regions: [] },
      { regions: ['eu', 'eu'] },
      { regions: ['EU'] },
      { serial: '01' },
      { key: 'short' },
      { notAfter: '2026-12-03 14:20:00Z' },
      { notAfter: '2026-11-30T14:20:00.5Z' },
      { notAfter: '2026-11-30T14:15:00.000Z' },
      { notAfter: '2026-11-30T14:17:00.000Z' },
      { owner: { kind: 'team', id: 'org_5d1e0b9a7c3f42e8b6a1d0c9e8f7a6b5' } },
    ])
      expect(altered(pass)).toEqual({ ok: false, reason: 'malformed' })
    expect(checkRelayPass({ ...valid, sig: 'x' }, expected(given.pass.validAt))).toEqual({ ok: false, reason: 'malformed' })
    for (const kid of ['', 'k'.repeat(257), 'tab\there', 'é'])
      expect(checkRelayPass({ ...valid, kid }, expected(given.pass.validAt)), kid).toEqual({ ok: false, reason: 'malformed' })
  })

  it('takes a kid in any form a signer chooses: the relay compares it and reads nothing into it', () => {
    const valid = Schema.decodeUnknownSync(Schema.Struct({ pass: Schema.Unknown, kid: Schema.String, sig: Schema.String }))(signedPass)
    for (const kid of ['self-hosted signer #2', 'k'.repeat(256), 'rk_88821f91fedc9c5feab4dcedc8de5610'])
      expect(checkRelayPass({ ...valid, kid }, expected(given.pass.validAt)).ok, kid).toBe(true)
    expect(checkRelayPass(null, expected(given.pass.validAt))).toEqual({ ok: false, reason: 'malformed' })
  })

  it('leaves the signature to the relay: a tampered pass reads, and it is the relay that refuses it', () => {
    expect(checkRelayPass(given.pass.tampered, expected(given.pass.validAt)).ok).toBe(true)
  })
})

describe('relay names', () => {
  it('reads every name the vectors hold valid as the relay does, and nothing else', () => {
    for (const valid of given.names.valid) {
      const read = readRelayName(valid.name, given.names.domain)
      expect(read).toEqual(
        valid.kind === 'home'
          ? { kind: 'home', home: valid.home, region: valid.region, door: 'api' }
          : { kind: 'link', region: valid.region },
      )
    }
    for (const invalid of given.names.invalid) expect(readRelayName(invalid, given.names.domain)).toBeUndefined()
  })

  it('names a workspace’s door for its workers beside its API’s, and reads it back as that door', () => {
    const api = relayNamesOf(home, ['eu', 'na'], RELAY_DOMAIN)
    const workers = relayWorkerNamesOf(api)
    expect(workers).toEqual([relayWorkerName(home, 'eu', RELAY_DOMAIN), relayWorkerName(home, 'na', RELAY_DOMAIN)])
    expect(workers[0]?.startsWith('w-')).toBe(true)
    expect(readRelayName(workers[0] ?? '', RELAY_DOMAIN)).toEqual({ kind: 'home', home, region: 'eu', door: 'workers' })
    expect(readRelayName((workers[1] ?? '').toUpperCase(), RELAY_DOMAIN)).toEqual({ kind: 'home', home, region: 'na', door: 'workers' })
    expect(Schema.is(RelayWorkerName)(workers[0])).toBe(true)
    expect(Schema.is(RelayWorkerName)(api[0])).toBe(false)
    // Only a workspace's own names become its workers': a link's name, or anything else, doesn't.
    expect(relayWorkerNamesOf([relayLinkName('eu', RELAY_DOMAIN), 'x-0.eu.althar-relay.net'])).toEqual([])
    for (const not of [
      `w-${'0'.repeat(31)}.eu.${RELAY_DOMAIN}`,
      `w--${'0'.repeat(32)}.eu.${RELAY_DOMAIN}`,
      `hw-${'0'.repeat(32)}.eu.${RELAY_DOMAIN}`,
    ])
      expect(readRelayName(not, RELAY_DOMAIN)).toBeUndefined()
  })

  it('names a workspace, its link and its region the way it reads them back', () => {
    expect(given.names.domain).toBe(RELAY_DOMAIN)
    const name = relayHomeName(home, 'eu', RELAY_DOMAIN)
    expect(name).toBe(given.names.valid[0]?.name)
    expect(readRelayName(relayLinkName('na', RELAY_DOMAIN), RELAY_DOMAIN)).toEqual({ kind: 'link', region: 'na' })
    expect(relayRegionHost('eu', RELAY_DOMAIN)).toBe('eu.althar-relay.net')
    expect(relayNamesOf(home, ['eu', 'na'], RELAY_DOMAIN)).toEqual([name, relayHomeName(home, 'na', RELAY_DOMAIN)])
    expect(Schema.is(RelayHomeName)(name)).toBe(true)
    expect(Schema.is(RelayHomeName)(name.toUpperCase())).toBe(false)
    expect(Schema.is(RelayHomeName)(`h-${'0'.repeat(32)}.eu.localhost`)).toBe(false)
    expect(Schema.is(RelayNames)([])).toBe(false)
    expect(Schema.is(RelayNames)(Array.from({ length: 9 }, () => name))).toBe(false)
  })
})

describe('relay names travel to clients as fields older ones ignore', () => {
  const relays = relayNamesOf(home, ['eu', 'na'], RELAY_DOMAIN)
  // As a phone reads it: the workspace's id keeps its key from before, homeId.
  const code = {
    protocol: 1,
    homeId: home,
    apiVersion: 1,
    origin: 'https://home.example:6769',
    tlsKeyPin: '0'.repeat(64),
    tlsCertificate: 'AAAA',
    token: 'A'.repeat(43),
    expiresAt: 1,
  }

  it('a pairing code carries them when the workspace has some, and reads without them', () => {
    expect(Schema.decodeUnknownSync(PairingCode)({ ...code, relays }).relays).toEqual(relays)
    expect(Schema.decodeUnknownSync(PairingCode)(code).relays).toBeUndefined()
    expect(Schema.decodeUnknownSync(PairingCode)(code).workspaceId).toBe(home)
    expect(() => Schema.decodeUnknownSync(PairingCode)({ ...code, relays: ['eu.althar-relay.net'] })).toThrow()
  })

  it('a decoder that doesn’t know a field drops it, as a phone built before relays does with these', () => {
    const { relays: _, ...older } = PairingCode.from.fields
    expect(Schema.decodeUnknownSync(Schema.Struct(older))({ ...code, relays })).toEqual(code)
  })

  it('connection info carries them too', () => {
    const info = {
      identity: { workspaceId: home, actorId: `act_${'1'.repeat(32)}`, deviceId: `dev_${'2'.repeat(32)}`, role: 'socket' },
      hostDeviceId: `dev_${'3'.repeat(32)}`,
      apiVersion: 1,
      appVersion: 'test',
      positions: { workspaceId: home, logs: [{ log: home, sequence: 0, checkpoint: null }] },
    }
    expect(Schema.decodeUnknownSync(ConnectionInfo)({ ...info, relays }).relays).toEqual(relays)
    expect(Schema.decodeUnknownSync(ConnectionInfo)(info).relays).toBeUndefined()
  })
})
