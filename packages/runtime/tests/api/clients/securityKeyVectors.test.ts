import { createHash, generateKeyPairSync, type KeyObject, randomBytes, sign } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { cbor } from '@althar/testing/attestations'
import type { ClientIdentity } from '@althar/contracts'
import { expect, it, vi } from 'vitest'

import { approvalKeyEnrollment } from '../../../src/api/clients/approvalKeyEnrollment'
import { makePermissionApprovals } from '../../../src/api/clients/permissionApprovals'

/*
 * What a security key's proof is taken for, as vectors, which the Rust runtime's check runs too (apps/runtime/crates/reach/
 * src/approvals/security_keys/tests.rs): decisions confirmed and keys registered with keys made here, whole and altered,
 * each with what the workspace makes of it. ALTHAR_WRITE_VECTORS=1 makes new ones; otherwise the ones written are held to
 * what the runtime does now.
 */
const VECTORS = join(import.meta.dirname, '../../../../../apps/runtime/crates/reach/tests/vectors/securityKeys.json')

/** What the next challenge is: the brokers make their own, so the one a proof is over is given back to them. */
const { next } = vi.hoisted(() => ({ next: { challenge: undefined as Buffer | undefined } }))
vi.mock('node:crypto', async (original) => {
  const crypto = await original<typeof import('node:crypto')>()
  return { ...crypto, randomBytes: (length: number) => (length === 32 ? next.challenge : undefined) ?? crypto.randomBytes(length) }
})
vi.mock('@simplewebauthn/server', async (original) => {
  const server = await original<typeof import('@simplewebauthn/server')>()
  return {
    ...server,
    generateRegistrationOptions: (options: Parameters<typeof server.generateRegistrationOptions>[0]) =>
      server.generateRegistrationOptions(
        next.challenge === undefined ? options : { ...options, challenge: Uint8Array.from(next.challenge) },
      ),
  }
})

const origin = new URL('https://my-home.example:6771')
const identity: ClientIdentity = {
  workspaceId: `home_${'1'.repeat(32)}`,
  actorId: `act_${'2'.repeat(32)}`,
  deviceId: `dev_${'3'.repeat(32)}`,
  role: 'socket',
}

/** Proofs given one after another of one key, each over a challenge of its own. */
interface Confirming {
  readonly name: string
  readonly credentialId: string
  readonly publicKey: string
  readonly proofs: ReadonlyArray<{ readonly challenge: string; readonly proof: unknown }>
  readonly confirmed: ReadonlyArray<boolean>
}
interface Registering {
  readonly name: string
  readonly challenge: string
  readonly proof: unknown
  readonly registered: { readonly credentialId: string; readonly publicKey: string } | null
}
interface Kept {
  readonly origin: string
  readonly confirming: ReadonlyArray<Confirming>
  readonly registering: ReadonlyArray<Registering>
}

const over = async <A>(challenge: string, make: () => A | Promise<A>): Promise<A> => {
  next.challenge = Buffer.from(challenge, 'base64url')
  try {
    return await make()
  } finally {
    next.challenge = undefined
  }
}

const confirmed = async (one: Omit<Confirming, 'confirmed'>): Promise<ReadonlyArray<boolean>> => {
  const { deviceId, workspaceId } = identity
  const { credentialId, publicKey } = one
  const approvals = makePermissionApprovals(origin, workspaceId, [{ deviceId, credentialId, publicKey }])
  const said: Array<boolean> = []
  for (const [index, { challenge, proof }] of one.proofs.entries()) {
    // Each once the last is over, as a device may have only so many waiting.
    const now = index * 90_000
    const code = await over(challenge, () =>
      approvals.begin(identity, { commandId: `cmd_${'4'.repeat(32)}`, attentionId: 'ask_a', decision: 'allow' }, 'Run it', null, now),
    )
    expect(approvals.view(code, now).publicKey.challenge).toBe(challenge)
    said.push(
      await approvals.verify(code, proof, now).then(
        () => true,
        () => false,
      ),
    )
  }
  return said
}

const registered = async ({ challenge, proof }: Omit<Registering, 'registered'>): Promise<Registering['registered']> => {
  const keys = approvalKeyEnrollment(origin, [])
  const code = await over(challenge, () => keys.begin(identity, 'Desktop', 0))
  expect(keys.view(code, 1).publicKey.challenge).toBe(challenge)
  try {
    const [key] = (await keys.finish(code, proof, 1)).manifest.credentials
    return key === undefined ? null : { credentialId: key.credentialId, publicKey: key.publicKey }
  } catch {
    return null
  }
}

const url = (bytes: Uint8Array) => Buffer.from(bytes).toString('base64url')
const sha256 = (bytes: Uint8Array | string) => createHash('sha256').update(bytes).digest()
/** A map of COSE's, by its numbers. */
const cose = (entries: ReadonlyArray<readonly [number, number | Buffer]>) => {
  const number = (value: number) => {
    const said = cbor(value < 0 ? -1 - value : value)
    if (value < 0) said[0]! |= 0x20
    return said
  }
  const each = entries.flatMap(([key, value]) => [number(key), typeof value === 'number' ? number(value) : cbor(value)])
  return Buffer.concat([Buffer.from([0xa0 | entries.length]), ...each])
}

interface Made {
  readonly publicKey: Buffer
  readonly sign: (message: Buffer) => Buffer
}
const part = (key: KeyObject, name: 'x' | 'y' | 'n' | 'e') => Buffer.from(String(key.export({ format: 'jwk' })[name]), 'base64url')
const KEYS = {
  ES256: (): Made => {
    const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
    const said = cose([[1, 2], [3, -7], [-1, 1], [-2, part(publicKey, 'x')], [-3, part(publicKey, 'y')]]) // prettier-ignore
    return { publicKey: said, sign: (message) => sign('sha256', message, privateKey) }
  },
  ES384: (): Made => {
    const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'secp384r1' })
    const said = cose([[1, 2], [3, -35], [-1, 2], [-2, part(publicKey, 'x')], [-3, part(publicKey, 'y')]]) // prettier-ignore
    return { publicKey: said, sign: (message) => sign('sha384', message, privateKey) }
  },
  EdDSA: (): Made => {
    const { privateKey, publicKey } = generateKeyPairSync('ed25519')
    const said = cose([[1, 1], [3, -8], [-1, 6], [-2, part(publicKey, 'x')]]) // prettier-ignore
    return { publicKey: said, sign: (message) => sign(null, message, privateKey) }
  },
  RS256: (): Made => {
    const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
    const said = cose([[1, 3], [3, -257], [-1, part(publicKey, 'n')], [-2, part(publicKey, 'e')]]) // prettier-ignore
    return { publicKey: said, sign: (message) => sign('sha256', message, privateKey) }
  },
}

interface Altered {
  /** Fields of the browser's own words, in place of or besides what it says. */
  readonly client?: Record<string, unknown>
  /** All of them, as text. */
  readonly clientText?: (text: string) => string
  readonly rp?: string
  readonly flags?: number
  readonly counter?: number
  /** What stands after what the authenticator says. */
  readonly after?: Buffer
  readonly cut?: number
  readonly signature?: (signature: Buffer) => Buffer
  readonly proof?: Record<string, unknown>
  readonly response?: Record<string, unknown>
}

const clientOf = (type: string, challenge: string, { client, clientText }: Altered) => {
  const text = JSON.stringify({ type, challenge, origin: origin.origin, crossOrigin: false, ...client })
  return Buffer.from(clientText?.(text) ?? text)
}
const header = ({ rp = origin.hostname, flags = 5, counter = 1 }: Altered) => {
  const said = Buffer.alloc(37)
  sha256(rp).copy(said)
  said[32] = flags
  said.writeUInt32BE(counter, 33)
  return said
}

const confirming = (name: string, key: Made, all: ReadonlyArray<Altered>): Omit<Confirming, 'confirmed'> => {
  const credentialId = url(randomBytes(32))
  const proofs = all.map((altered) => {
    const challenge = url(randomBytes(32))
    const client = clientOf('webauthn.get', challenge, altered)
    const whole = Buffer.concat([header(altered), altered.after ?? Buffer.alloc(0)])
    const data = whole.subarray(0, altered.cut ?? whole.length)
    const signature = key.sign(Buffer.concat([data, sha256(client)]))
    const response = {
      clientDataJSON: url(client),
      authenticatorData: url(data),
      signature: url(altered.signature?.(signature) ?? signature),
      ...altered.response,
    }
    return { challenge, proof: { id: credentialId, rawId: credentialId, type: 'public-key', response, ...altered.proof } }
  })
  return { name, credentialId, publicKey: url(key.publicKey), proofs }
}

/** What a key says it vouches for itself with. */
type Vouches = (message: Buffer) => { readonly fmt: string; readonly attStmt: Parameters<typeof cbor>[0] | Buffer }
const none: Vouches = () => ({ fmt: 'none', attStmt: {} })

const registering = (name: string, key: Made, altered: Altered = {}, vouches: Vouches = none): Omit<Registering, 'registered'> => {
  const challenge = url(randomBytes(32))
  const id = randomBytes(32)
  const client = clientOf('webauthn.create', challenge, altered)
  const attested = [Buffer.alloc(16), Buffer.from([0, id.length]), id, key.publicKey]
  const whole = Buffer.concat([header({ flags: 0x45, counter: 0, ...altered }), ...attested, altered.after ?? Buffer.alloc(0)])
  const data = whole.subarray(0, altered.cut ?? whole.length)
  const { fmt, attStmt } = vouches(Buffer.concat([data, sha256(client)]))
  const object = Buffer.concat([
    Buffer.from([0xa3]),
    cbor('fmt'),
    cbor(fmt),
    cbor('attStmt'),
    Buffer.isBuffer(attStmt) ? attStmt : cbor(attStmt),
    cbor('authData'),
    cbor(data),
  ])
  const response = { clientDataJSON: url(client), attestationObject: url(object), ...altered.response }
  return { name, challenge, proof: { id: url(id), rawId: url(id), type: 'public-key', response, ...altered.proof } }
}

/** What a browser may say of the ceremony that either kind of proof is refused for, or isn't. */
const CEREMONIES: ReadonlyArray<readonly [string, Altered]> = [
  ['at another address', { client: { origin: 'https://lookalike.example' } }],
  ['at another port', { client: { origin: 'https://my-home.example' } }],
  ['over another challenge', { client: { challenge: url(Buffer.alloc(32)) } }],
  ['of another kind', { client: { type: 'payment.get' } }],
  ['in another page', { client: { crossOrigin: true } }],
  ['crossOrigin null', { client: { crossOrigin: null } }],
  ['crossOrigin not said', { client: { crossOrigin: undefined } }],
  ['under a page above', { client: { topOrigin: origin.origin } }],
  ['with more said', { client: { other_keys_can_be_added_here: 'do not compare' } }],
  ['token binding present', { client: { tokenBinding: { status: 'present', id: 'a' } } }],
  ['token binding supported', { client: { tokenBinding: { status: 'supported' } } }],
  ['token binding notSupported', { client: { tokenBinding: { status: 'notSupported' } } }],
  ['token binding not-supported', { client: { tokenBinding: { status: 'not-supported' } } }],
  ['token binding unsaid', { client: { tokenBinding: {} } }],
  ['token binding null', { client: { tokenBinding: null } }],
  ['words after a mark of their order', { clientText: (text) => `\uFEFF${text}` }],
  ['words that are no JSON', { clientText: (text) => text.slice(1) }],
  ['words that are a list', { clientText: () => '[]' }],
  ['for another name', { rp: 'lookalike.example' }],
  ['no words', { response: { clientDataJSON: '' } }],
  ['words padded', { response: { clientDataJSON: 'e30=' } }],
  ['of another type', { proof: { type: 'password' } }],
  ['its raw id another', { proof: { rawId: url(Buffer.alloc(32)) } }],
  ['with more beside it', { proof: { clientExtensionResults: { credProps: {} }, authenticatorAttachment: 'platform' } }],
]

const fresh = (): { confirming: Array<Omit<Confirming, 'confirmed'>>; registering: Array<Omit<Registering, 'registered'>> } => {
  const key = KEYS.ES256()
  const one = (name: string, altered: Altered) => confirming(name, key, [altered])
  const broken = (bytes: Buffer) => {
    const other = Buffer.from(bytes)
    other[other.length - 1]! ^= 1
    return other
  }
  const extension = cbor({ a: 1 })
  const other = KEYS.ES256()
  return {
    confirming: [
      ...Object.entries(KEYS).map(([name, make]) => confirming(`a key of ${name}`, make(), [{}])),
      ...Object.entries(KEYS).map(([name, make]) => confirming(`a broken signature of ${name}`, make(), [{ signature: broken }])),
      ...CEREMONIES.map(([name, altered]) => one(name, altered)),
      one('the ceremony of a new key', { client: { type: 'webauthn.create' } }),
      one('its owner there and not verified', { flags: 1 }),
      one('its owner verified and not there', { flags: 4 }),
      one('a key that can be copied', { flags: 0x0d }),
      one('a key that was copied', { flags: 0x1d }),
      one('copied and yet not to be', { flags: 0x15 }),
      one('flags kept for later', { flags: 0x27 }),
      one('more said of it', { flags: 0x85, after: extension }),
      one('more promised than said', { flags: 0x85 }),
      one('more said than promised', { after: extension }),
      one('something after what more is said', { flags: 0x85, after: Buffer.concat([extension, Buffer.from([0])]) }),
      one('an authenticator that says too little', { cut: 36 }),
      one('signed by another key', { response: { signature: url(other.sign(Buffer.from('made-up-for-a-test'))) } }),
      one('another key’s id', { proof: { id: url(Buffer.alloc(32)), rawId: url(Buffer.alloc(32)) } }),
      one('whose it is', { response: { userHandle: url(Buffer.from(identity.deviceId)) } }),
      one('whose it is, said as nobody', { response: { userHandle: null } }),
      one('whose it is, said too long', { response: { userHandle: 'a'.repeat(129) } }),
      one('no signature', { response: { signature: undefined } }),
      confirming('a key that counts', key, [
        { counter: 4 },
        { counter: 5 },
        { counter: 5 },
        { counter: 3 },
        { counter: 0 },
        { counter: 9 },
      ]),
      confirming('a key that never counts', key, [{ counter: 0 }, { counter: 0 }]),
      confirming('a key that starts to count', key, [{ counter: 0 }, { counter: 1 }, { counter: 1 }]),
      confirming('a refused proof counts for nothing', key, [{ counter: 2 }, { counter: 7, signature: broken }, { counter: 3 }]),
    ],
    registering: [
      ...Object.entries(KEYS).map(([name, make]) => registering(`a new key of ${name}`, make())),
      ...CEREMONIES.map(([name, altered]) => registering(name, key, altered)),
      registering('the ceremony of a decision', key, { client: { type: 'webauthn.get' } }),
      registering('its owner there and not verified', key, { flags: 0x41 }),
      registering('its owner verified and not there', key, { flags: 0x44 }),
      registering('a key that can be copied', key, { flags: 0x4d }),
      registering('a key that was copied', key, { flags: 0x5d }),
      registering('no key said to be made', key, { flags: 5 }),
      registering('more said of it', key, { flags: 0xc5, after: extension }),
      registering('more said than promised', key, { after: extension }),
      registering('a key cut short', key, { cut: 100 }),
      registering('none, and yet vouched for', key, {}, () => ({ fmt: 'none', attStmt: { a: 1 } })),
      registering('vouched for as nobody does', key, {}, () => ({ fmt: 'made-up', attStmt: {} })),
      ...(['ES256', 'EdDSA', 'RS256'] as const).map((name) => {
        const [made, alg] = [KEYS[name](), { ES256: -7, EdDSA: -8, RS256: -257 }[name]]
        return registering(`vouched for by itself, of ${name}`, made, {}, (message) => itself(alg, made.sign(message)))
      }),
      registering('vouched for by itself, broken', key, {}, (message) => itself(-7, broken(key.sign(message)))),
      registering('vouched for by itself, by another algorithm', key, {}, (message) => itself(-257, key.sign(message))),
      registering('vouched for by another key', key, {}, (message) => itself(-7, other.sign(message))),
    ],
  }
}

/** A `packed` statement with no certificate: `{alg, sig}`. */
const itself = (alg: number, signature: Buffer): ReturnType<Vouches> => {
  const said = cbor(-1 - alg)
  said[0]! |= 0x20
  return { fmt: 'packed', attStmt: Buffer.concat([Buffer.from([0xa2]), cbor('alg'), said, cbor('sig'), cbor(signature)]) }
}

const written = ({ origin: at, confirming: confirms, registering: registers }: Kept) => {
  const lines = (all: ReadonlyArray<unknown>) => all.map((one) => `    ${JSON.stringify(one)}`).join(',\n')
  return `{\n  "origin": ${JSON.stringify(at)},\n  "confirming": [\n${lines(confirms)}\n  ],\n  "registering": [\n${lines(registers)}\n  ]\n}\n`
}

it('takes the proofs written, and refuses the others, as they were written', async () => {
  const writes = process.env.ALTHAR_WRITE_VECTORS === '1'
  // Through JSON, so what is asked is what the file holds.
  const kept = writes ? undefined : (JSON.parse(readFileSync(VECTORS, 'utf8')) as Kept)
  const cases = kept ?? (JSON.parse(JSON.stringify(fresh())) as ReturnType<typeof fresh>)
  const now: { confirming: Array<Confirming>; registering: Array<Registering> } = { confirming: [], registering: [] }
  for (const { name, credentialId, publicKey, proofs } of cases.confirming) {
    const one = { name, credentialId, publicKey, proofs }
    now.confirming.push({ ...one, confirmed: await confirmed(one) })
  }
  for (const { name, challenge, proof } of cases.registering) {
    const one = { name, challenge, proof }
    now.registering.push({ ...one, registered: await registered(one) })
  }
  const all: Kept = { origin: origin.origin, ...now }
  if (writes) writeFileSync(VECTORS, written(all))
  else expect(all).toEqual(kept)
})
