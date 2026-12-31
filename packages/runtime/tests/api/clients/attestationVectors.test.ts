import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { TestClock } from 'effect/testing'

import { type AttestationInput, AttestationVerifier } from '../../../src/api/clients/attestation'
import { type Cbor, readCbor } from '../../../src/kit/encoding/cbor'
import { bigIntegerOf, bitsOf, booleanOf, type Der, ENUMERATED, integerOf, oidOf, readDer, timeOf } from '../../../src/kit/encoding/der'
import {
  androidChain,
  appAttestation,
  type AppAttesting,
  approvalKey,
  clientDataOf,
  cbor,
  der,
  type Described,
  NOW,
  root,
  SIGNER,
} from '@althar/testing/attestations'

/*
 * What a phone's attestation proves, as vectors, which the Rust runtime's verifier runs too (apps/runtime/crates/reach/tests/
 * attestation.rs): attestations of every kind made here, and genuine ones, each with what the verifier makes of it, byte for
 * byte as the record keeps it; and what the readers under it make of a value written well, badly or two ways.
 * ALTHAR_WRITE_VECTORS=1 makes new ones; otherwise the ones written are held to what the runtime does now.
 */
const VECTORS = join(import.meta.dirname, '../../../../../apps/runtime/crates/reach/tests/vectors/attestation.json')

/** What the workspace expects, where it isn't its own: roots as their DER in base64. */
interface Expecting {
  readonly android?: string
  readonly apple?: string
  readonly package?: string
  readonly signers?: ReadonlyArray<string>
  readonly appId?: string
  readonly development?: boolean
}
interface Attestation {
  readonly name: string
  readonly at: number
  readonly expecting: Expecting
  readonly input: AttestationInput
}
/** One value of DER: how it is read, and its bytes in hexadecimal. */
type Reading = readonly [as: keyof typeof READINGS, hex: string]

const testRoot = root('Test attestation root')
const testAppleRoot = root('Test App Attestation Root')
const base64 = (bytes: Uint8Array) => Buffer.from(bytes).toString('base64')
const TESTS: Expecting = { android: base64(testRoot.der), apple: base64(testAppleRoot.der) }

const READINGS = {
  integer: (value: Der) => integerOf(value),
  enumerated: (value: Der) => integerOf(value, ENUMERATED),
  serial: (value: Der) => {
    const number = bigIntegerOf(value)
    return number < 0n ? `-${(-number).toString(16)}` : number.toString(16)
  },
  identifier: (value: Der) => oidOf(value),
  time: (value: Der) => timeOf(value),
  boolean: (value: Der) => booleanOf(value),
  bits: (value: Der) => Buffer.from(bitsOf(value)).toString('hex'),
}

const nonceOf = (first: number) => Buffer.from(Array.from({ length: 32 }, (_, i) => (first + i) % 256))

const android = (
  name: string,
  described: Partial<Described> = {},
  { at = NOW, expecting = {}, ...chain }: Partial<Parameters<typeof androidChain>[0]> & Partial<Attestation> = {},
  changed: (input: AttestationInput) => AttestationInput = (input) => input,
): Attestation => {
  const key = approvalKey()
  const nonce = nonceOf(0)
  const made = androidChain({ key: key.publicKey, described: { challenge: nonce, ...described }, root: testRoot, ...chain })
  const input: AttestationInput = {
    platform: 'android',
    attestation: made.chain,
    publicKey: key.base64url,
    nonce: nonce.toString('base64url'),
  }
  return { name, at, expecting: { ...TESTS, ...expecting }, input: changed(input) }
}

const ios = (
  name: string,
  { at = NOW, expecting = {}, ...attesting }: Partial<AppAttesting> & Partial<Attestation> = {},
  changed: (input: AttestationInput) => AttestationInput = (input) => input,
): Attestation => {
  const key = approvalKey()
  const nonce = nonceOf(100).toString('base64url')
  const { attestation } = appAttestation({ clientDataHash: clientDataOf(key.base64url, nonce), root: testAppleRoot, ...attesting })
  const input: AttestationInput = { platform: 'ios', attestation, publicKey: key.base64url, nonce, unlock: 'biometric' }
  return { name, at, expecting: { ...TESTS, ...expecting }, input: changed(input) }
}

const fixture = (file: string) => readFileSync(new URL(`../../support/fixtures/attestations/${file}`, import.meta.url), 'utf8')
/** A genuine chain, checked for the key it is of, by another app, as published. */
const genuine = (name: string, file: string, at: number, challenge: string, expecting: Expecting): Attestation => {
  const attestation = (fixture(file).match(/-----BEGIN CERTIFICATE-----[\s\S]*?-----END CERTIFICATE-----/g) ?? []).map((one) =>
    Buffer.from(one.replace(/-----[A-Z ]+-----|\s/g, ''), 'base64').toString('base64url'),
  )
  // The key the leaf is of: its SubjectPublicKeyInfo, P-256's, wherever it stands in it.
  const leaf = Buffer.from(attestation[0]!, 'base64url')
  const spki = leaf.indexOf(Buffer.from('3059301306072a8648ce3d020106082a8648ce3d030107034200', 'hex'))
  const publicKey = leaf.subarray(spki, spki + 91).toString('base64url')
  return {
    name,
    at,
    expecting,
    input: { platform: 'android', attestation, publicKey, nonce: Buffer.from(challenge).toString('base64url') },
  }
}

const attestations = (): ReadonlyArray<Attestation> => {
  const theirs = { package: 'com.google.android.attestation' }
  const provisioned = ['provisionedChain.pem', Date.UTC(2026, 10, 15), '146aaf16-7814-4e44-acdb-e5d652a7b602'] as const
  const factory = ['factoryChain.pem', NOW, '912895e0-3e19-4327-a0fb-91e2f3f46cdb'] as const
  return [
    android('a StrongBox key a face or finger unlocks'),
    android('a TEE key the screen lock unlocks', { securityLevel: 1, authType: 1 }),
    android('a key either unlocks', { authType: 3 }),
    android('an unlock of an unknown kind', { authType: 4 }),
    android('a maker’s chain past its dates', {}, { factory: true, authorityUntil: NOW - 1000 }),
    android('Google’s chain past its dates', {}, { authorityUntil: NOW - 1000 }),
    android('a chain not valid yet', {}, { at: NOW - 30 * 24 * 60 * 60_000 }),
    android('an app signed as one pinned', {}, { expecting: { signers: [SIGNER.toString('hex')] } }),
    android('an app signed otherwise', {}, { expecting: { signers: ['ab'.repeat(32)] } }),
    android('another root’s chain', {}, { root: root('Another root') }),
    android('a leaf signed by another', {}, { brokenAt: 'leaf' }),
    android('an authority signed by another', {}, { brokenAt: 'authority' }),
    android('a chain extended', {}, { describedAbove: true }),
    android('another challenge', { challenge: Buffer.alloc(32, 7) }),
    android('another app', { package: 'dev.someone.else' }),
    android('an RSA key', { algorithm: 1 }),
    android('a key in software', { securityLevel: 0 }),
    android('an unknown security level', { securityLevel: 3 }),
    android('a key imported', { origin: 2 }),
    android('a key that needs no unlock', { noAuthRequired: true, authType: null }),
    android('a key with no unlock enforced', { authType: null }),
    android('an unlock that lasts', { authTimeout: 30 }),
    android('an unlock that lasts no time', { authTimeout: 0 }),
    android('a system unverified', { bootState: 2 }),
    android('a bootloader unlocked', { deviceLocked: false }),
    android('another key', {}, {}, (input) => ({ ...input, publicKey: approvalKey().base64url })),
    android('a certificate that is none', {}, {}, (input) => ({
      ...input,
      attestation: [...input.attestation.slice(0, 2), 'AAAA', ...input.attestation.slice(3)],
    })),
    android('a chain too short', {}, {}, (input) => ({ ...input, attestation: input.attestation.slice(0, 2) })),
    android('no nonce', {}, {}, (input) => ({ ...input, nonce: 'AB' })),
    genuine('a phone’s, provisioned by Google, needing no unlock', ...provisioned, theirs),
    genuine('a phone’s, provisioned by Google, of another app', ...provisioned, {}),
    genuine('a phone’s, provisioned by Google, past its dates', provisioned[0], NOW, provisioned[2], theirs),
    genuine('a phone’s, provisioned by its maker, needing no unlock', ...factory, theirs),
    genuine('a phone’s, to a root not pinned', ...factory, { ...TESTS, ...theirs }),
    ios('an app from the App Store'),
    ios('an app that says nothing of its unlock', {}, ({ unlock: _, ...input }) => input),
    ios('a development build', { aaguid: 'development' }),
    ios('a development build, in development', { aaguid: 'development', expecting: { development: true } }),
    ios('another root’s attestation', { root: root('Another root') }),
    ios('a credential signed by another', { brokenAt: 'credential' }),
    ios('another app’s attestation', { appId: '59A9XM7G7P.dev.someone.else' }),
    ios('a key used already', { counter: 1 }),
    ios('another key’s id', { keyId: Buffer.alloc(32, 1) }),
    ios('over another approval key', {}, (input) => ({ ...input, publicKey: approvalKey().base64url })),
    ios('over another enrollment', {}, (input) => ({ ...input, nonce: Buffer.alloc(32, 9).toString('base64url') })),
    ios('past its dates', { at: NOW + 3 * 24 * 60 * 60_000 }),
    ios('a key and no attestation', {}, (input) => ({ ...input, attestation: [input.attestation[0]!] })),
    ios('an empty map', {}, (input) => ({ ...input, attestation: [input.attestation[0]!, 'oA'] })),
  ]
}

const hex = (bytes: Uint8Array) => Buffer.from(bytes).toString('hex')
const text = (tag: number, said: string) => hex(Buffer.concat([Buffer.from([tag, said.length]), Buffer.from(said, 'latin1')]))
const readings = (): ReadonlyArray<Reading> => [
  ...[0, 1, 127, 128, 65_535, 2 ** 53 - 1, 2n ** 53n, 2n ** 64n].flatMap((value): ReadonlyArray<Reading> => {
    const written = hex(der.integer(value))
    return [
      ['integer', written],
      ['serial', written],
    ]
  }),
  // Negative, longer than it need be, past what is held, empty, and of another tag.
  ...[
    '0201ff',
    '02020080',
    '0203000001',
    '0203ffff80',
    '020900ffffffffffffffff',
    '0209ff7fffffffffffffff',
    '0200',
    '0a0102',
    '220101',
  ].flatMap((written): ReadonlyArray<Reading> => [
    ['integer', written],
    ['serial', written],
    ['enumerated', written],
  ]),
  // Lengths and tags said otherwise than DER says them, or running past the end.
  ...['02810101', '0282000101', '02800100', '0285000000000101', '0202', '02', '', '020101ff', '1f1f00', '1f800100', '9f1f00'].map(
    (written): Reading => ['integer', written],
  ),
  ...['1.2.840.10045.4.3.2', '2.5.4.5', '0.9', '1.39.1', '2.999'].map((dotted): Reading => ['identifier', hex(der.oid(dotted))]),
  ...['0600', '060180', '06032a8001', '060a2affffffffffffffff7f', '06022a80', '060188', '0603883701'].map((written): Reading => [
    'identifier',
    written,
  ]),
  ...[
    text(0x17, '261220000000Z'),
    text(0x17, '500101000000Z'),
    text(0x17, '491231235959Z'),
    text(0x18, '20480101000000Z'),
    text(0x18, '00500101000000Z'),
    text(0x18, '99991231235959Z'),
    text(0x17, '260230000000Z'),
    text(0x17, '260001000000Z'),
    text(0x17, '260101240000Z'),
    text(0x17, '260101006000Z'),
    text(0x17, '260101000060Z'),
    text(0x17, '2601010000Z'),
    text(0x17, '260101000000+0000'),
    text(0x18, '20260101000000.5Z'),
    text(0x18, '202601010000é0Z'),
    text(0x16, '260101000000Z'),
  ].map((written): Reading => ['time', written]),
  ...['010100', '0101ff', '010101', '0100', '01020000'].map((written): Reading => ['boolean', written]),
  ...['030100', '030200ff', '03020780', '0300'].map((written): Reading => ['bits', written]),
]

const cborReadings = (): ReadonlyArray<string> => [
  hex(cbor({ fmt: 'x', list: [1, 24, 300, 70_000], bytes: Buffer.from([1, 2]) })),
  // Numbers at their widest, negative, and one past what is held.
  '1b001fffffffffffff',
  '1b0020000000000000',
  '3b001ffffffffffffe',
  '20',
  // The simple values, and those that aren't read: a float, a tag, a length not said.
  'f4',
  'f5',
  'f6',
  'f7',
  'f90000',
  'c000',
  '5f4101ff',
  '1c',
  // Text that isn't, a map with a key twice or of another kind, and what runs past its end or goes on after it.
  '61ff',
  'a201010102',
  'a1f401',
  'a10102',
  '4201',
  '0101',
  '',
  '9a00000401',
  `${'81'.repeat(16)}00`,
  `${'81'.repeat(17)}00`,
]

/** What `read` makes of it, or none where it doesn't read. */
const orNone = <A>(read: () => A): A | null => {
  try {
    return read()
  } catch {
    return null
  }
}
const said = (value: Cbor): unknown =>
  value === undefined
    ? { undefined: true }
    : value instanceof Uint8Array
      ? { bytes: hex(value) }
      : value instanceof Map
        ? { map: [...value].map(([key, inner]) => [key, said(inner)]) }
        : Array.isArray(value)
          ? value.map(said)
          : value

const verified = ({ at, expecting, input }: Attestation) =>
  Effect.gen(function* () {
    yield* TestClock.setTime(at)
    const verifier = yield* AttestationVerifier
    return yield* verifier.verify(input).pipe(
      Effect.map(({ protection, unlock, summary }) => ({ protection, unlock, summary: JSON.stringify(summary) })),
      Effect.catch(({ why }) => Effect.succeed({ refused: why })),
    )
  }).pipe(
    Effect.provide(
      AttestationVerifier.phones({
        ...(expecting.package === undefined ? {} : { androidPackage: expecting.package }),
        ...(expecting.signers === undefined ? {} : { androidSigners: expecting.signers }),
        ...(expecting.appId === undefined ? {} : { appleAppId: expecting.appId }),
        ...(expecting.development === undefined ? {} : { development: expecting.development }),
        roots: {
          ...(expecting.android === undefined ? {} : { android: [Buffer.from(expecting.android, 'base64')] }),
          ...(expecting.apple === undefined ? {} : { apple: Buffer.from(expecting.apple, 'base64') }),
        },
      }),
    ),
  )

interface Vectors {
  readonly attestations: ReadonlyArray<Attestation & { readonly comes: unknown }>
  readonly der: ReadonlyArray<{ readonly as: Reading[0]; readonly hex: string; readonly reads: unknown }>
  readonly cbor: ReadonlyArray<{ readonly hex: string; readonly reads: unknown }>
}
/** Each of what is asked, with what the runtime makes of it now. */
const answered = (asked: {
  readonly attestations: ReadonlyArray<Attestation>
  readonly der: ReadonlyArray<Reading>
  readonly cbor: ReadonlyArray<string>
}) =>
  Effect.gen(function* () {
    const made = yield* Effect.forEach(asked.attestations, ({ name, at, expecting, input }) =>
      Effect.map(verified({ name, at, expecting, input }), (comes) => ({ name, at, expecting, input, comes })),
    )
    return {
      attestations: made,
      der: asked.der.map(([as, written]) => ({
        as,
        hex: written,
        reads: orNone(() => READINGS[as](readDer(Buffer.from(written, 'hex')))),
      })),
      cbor: asked.cbor.map((written) => ({ hex: written, reads: orNone(() => ({ value: said(readCbor(Buffer.from(written, 'hex'))) })) })),
    } satisfies Vectors
  })

describe('what an attestation proves, as vectors', () => {
  it.effect('is what the Rust runtime’s verifier is held to', () =>
    Effect.gen(function* () {
      if (process.env.ALTHAR_WRITE_VECTORS === '1') {
        const made = yield* answered({ attestations: attestations(), der: readings(), cbor: cborReadings() })
        writeFileSync(VECTORS, `${JSON.stringify(made, null, 2)}\n`)
      }
      const kept = JSON.parse(readFileSync(VECTORS, 'utf8')) as Vectors
      const now = yield* answered({
        attestations: kept.attestations,
        der: kept.der.map(({ as, hex: written }) => [as, written]),
        cbor: kept.cbor.map(({ hex: written }) => written),
      })
      assert.deepStrictEqual(kept, JSON.parse(JSON.stringify(now)))
      // Every kind there is now was written.
      assert.deepStrictEqual(
        kept.attestations.map(({ name }) => name),
        attestations().map(({ name }) => name),
        'Run this test with ALTHAR_WRITE_VECTORS=1 to write the vectors again, and review their diff.',
      )
    }),
  )
})
