import { createHash, generateKeyPairSync, type KeyObject, randomBytes, sign } from 'node:crypto'

/*
 * Attestations made here, as a phone's would be, signed by roots the test makes and pins in the verifier in Google's
 * and Apple's place: an Android key's certificate chain with its KeyDescription, and an App Attest attestation object.
 * Each part may be made otherwise, so a test makes the one a refusal is about. A small DER and CBOR writer makes them.
 */

// DER.
const lengthOf = (n: number) => {
  if (n < 0x80) return Buffer.from([n])
  const bytes: Array<number> = []
  for (let v = n; v > 0; v = Math.floor(v / 256)) bytes.unshift(v % 256)
  return Buffer.from([0x80 | bytes.length, ...bytes])
}
/** A tag's leading bytes: its class and form, and its number, in base 128 past 30. */
const tagOf = (tagClass: number, constructed: boolean, tag: number) => {
  const lead = (tagClass << 6) | (constructed ? 0x20 : 0)
  if (tag < 31) return Buffer.from([lead | tag])
  const digits = [tag & 0x7f]
  for (let v = tag >> 7; v > 0; v >>= 7) digits.unshift((v & 0x7f) | 0x80)
  return Buffer.from([lead | 0x1f, ...digits])
}
const element = (tag: Buffer, body: Buffer) => Buffer.concat([tag, lengthOf(body.length), body])
export const der = {
  sequence: (...parts: ReadonlyArray<Buffer>) => element(tagOf(0, true, 0x10), Buffer.concat(parts)),
  set: (...parts: ReadonlyArray<Buffer>) => element(tagOf(0, true, 0x11), Buffer.concat(parts)),
  integer: (value: number | bigint) => {
    let hex = BigInt(value).toString(16)
    if (hex.length % 2 === 1) hex = `0${hex}`
    const bytes = Buffer.from(hex, 'hex')
    return element(tagOf(0, false, 0x02), (bytes[0]! & 0x80) !== 0 ? Buffer.concat([Buffer.from([0]), bytes]) : bytes)
  },
  enumerated: (value: number) => element(tagOf(0, false, 0x0a), Buffer.from([value])),
  boolean: (value: boolean) => element(tagOf(0, false, 0x01), Buffer.from([value ? 0xff : 0])),
  null: () => element(tagOf(0, false, 0x05), Buffer.alloc(0)),
  octets: (body: Uint8Array) => element(tagOf(0, false, 0x04), Buffer.from(body)),
  bits: (body: Uint8Array) => element(tagOf(0, false, 0x03), Buffer.concat([Buffer.from([0]), body])),
  utf8: (text: string) => element(tagOf(0, false, 0x0c), Buffer.from(text, 'utf8')),
  printable: (text: string) => element(tagOf(0, false, 0x13), Buffer.from(text, 'ascii')),
  oid: (dotted: string) => {
    const [first, second, ...rest] = dotted.split('.').map(Number)
    const bytes = [first! * 40 + second!]
    for (const value of rest) {
      const digits = [value & 0x7f]
      for (let v = Math.floor(value / 128); v > 0; v = Math.floor(v / 128)) digits.unshift((v & 0x7f) | 0x80)
      bytes.push(...digits)
    }
    return element(tagOf(0, false, 0x06), Buffer.from(bytes))
  },
  time: (at: number) => {
    const text = new Date(at).toISOString().replace(/[-T:]/g, '').slice(0, 14)
    return new Date(at).getUTCFullYear() < 2050
      ? element(tagOf(0, false, 0x17), Buffer.from(`${text.slice(2)}Z`, 'ascii'))
      : element(tagOf(0, false, 0x18), Buffer.from(`${text}Z`, 'ascii'))
  },
  /** `[tag] EXPLICIT`, context-specific. */
  explicit: (tag: number, body: Buffer) => element(tagOf(2, true, tag), body),
}

export interface Pair {
  readonly privateKey: KeyObject
  /** SubjectPublicKeyInfo, DER. */
  readonly publicKey: Buffer
}
export const pair = (namedCurve: 'P-256' | 'P-384' = 'P-256'): Pair => {
  const made = generateKeyPairSync('ec', { namedCurve })
  return { privateKey: made.privateKey, publicKey: made.publicKey.export({ format: 'der', type: 'spki' }) }
}

/** A name of one attribute: a common name, or a serial number as a phone maker's certificates are named. */
export const name = (value: string, attribute: 'cn' | 'serialNumber' = 'cn') =>
  der.sequence(
    der.set(der.sequence(der.oid(attribute === 'cn' ? '2.5.4.3' : '2.5.4.5'), attribute === 'cn' ? der.utf8(value) : der.printable(value))),
  )

const YEAR = 365 * 24 * 60 * 60_000
/** When the tests check what they make: 20 Dec 2026, as the test's clock is set. */
export const NOW = Date.UTC(2026, 11, 20)

export interface Issued {
  readonly der: Buffer
  /** Its serial number, lowercase hex, as Google's revocation list keys it. */
  readonly serial: string
  readonly pair: Pair
  readonly name: Buffer
}

/** A certificate for `pair`'s key, signed by `issuer`'s, or by its own for a root. */
export const issue = (options: {
  readonly name: Buffer
  readonly pair: Pair
  readonly issuer?: Issued
  readonly serial?: bigint
  readonly notBefore?: number
  readonly notAfter?: number
  readonly extensions?: ReadonlyArray<readonly [string, Buffer]>
  /** Signed with another key than its issuer's, as a chain broken. */
  readonly signer?: KeyObject
}): Issued => {
  const signer = options.signer ?? options.issuer?.pair.privateKey ?? options.pair.privateKey
  const p384 = signer.asymmetricKeyDetails?.namedCurve === 'secp384r1'
  const algorithm = der.sequence(der.oid(p384 ? '1.2.840.10045.4.3.3' : '1.2.840.10045.4.3.2'))
  const extensions = options.extensions ?? []
  const serial = options.serial ?? BigInt(`0x${randomBytes(8).toString('hex')}`) + 1n
  const tbs = der.sequence(
    der.explicit(0, der.integer(2)),
    der.integer(serial),
    algorithm,
    options.issuer?.name ?? options.name,
    der.sequence(der.time(options.notBefore ?? NOW - 5 * YEAR), der.time(options.notAfter ?? NOW + 5 * YEAR)),
    options.name,
    options.pair.publicKey,
    ...(extensions.length === 0
      ? []
      : [der.explicit(3, der.sequence(...extensions.map(([id, value]) => der.sequence(der.oid(id), der.octets(value)))))]),
  )
  const signature = sign(p384 ? 'sha384' : 'sha256', tbs, { key: signer, dsaEncoding: 'der' })
  return { der: der.sequence(tbs, algorithm, der.bits(signature)), serial: serial.toString(16), pair: options.pair, name: options.name }
}

export const root = (label: string) => issue({ name: name(label), pair: pair('P-384') })

// Android.

/** What a KeyDescription says, as a phone's StrongBox or TEE would for an approval key, each part to be said otherwise. */
export interface Described {
  readonly challenge: Uint8Array
  /** 0 Software, 1 TrustedEnvironment, 2 StrongBox. */
  readonly securityLevel?: number
  readonly package?: string
  readonly signer?: Buffer
  readonly algorithm?: number
  readonly origin?: number
  readonly noAuthRequired?: boolean
  /** HardwareAuthenticatorType's bits: 1 the screen lock, 2 a face or finger; none, none enforced. */
  readonly authType?: number | null
  readonly authTimeout?: number
  readonly deviceLocked?: boolean
  /** 0 Verified, 1 SelfSigned, 2 Unverified, 3 Failed. */
  readonly bootState?: number
}

/** Althar's app's signing certificate's digest, as a test says it. */
export const SIGNER = createHash('sha256').update('Althar’s signing certificate').digest()

export const keyDescription = (described: Described) => {
  const list = (entries: ReadonlyArray<readonly [number, Buffer] | undefined>) =>
    der.sequence(...entries.filter((entry) => entry !== undefined).map(([tag, value]) => der.explicit(tag, value)))
  const application = der.sequence(
    der.set(der.sequence(der.octets(Buffer.from(described.package ?? 'dev.althar.mobile', 'utf8')), der.integer(7))),
    der.set(der.octets(described.signer ?? SIGNER)),
  )
  const level = described.securityLevel ?? 2
  const authType = described.authType === undefined ? 2 : described.authType
  return der.sequence(
    der.integer(400),
    der.enumerated(level),
    der.integer(400),
    der.enumerated(level),
    der.octets(described.challenge),
    der.octets(Buffer.alloc(0)),
    list([
      [701, der.integer(1_766_188_800_000)],
      [709, der.octets(application)],
    ]),
    list([
      [1, der.set(der.integer(2))],
      [2, der.integer(described.algorithm ?? 3)],
      [3, der.integer(256)],
      [10, der.integer(1)],
      described.noAuthRequired === true ? [503, der.null()] : undefined,
      authType === null ? undefined : [504, der.integer(authType)],
      described.authTimeout === undefined ? undefined : [505, der.integer(described.authTimeout)],
      [509, der.null()],
      [702, der.integer(described.origin ?? 0)],
      [
        704,
        der.sequence(
          der.octets(createHash('sha256').update('boot key').digest()),
          der.boolean(described.deviceLocked ?? true),
          der.enumerated(described.bootState ?? 0),
          der.octets(createHash('sha256').update('boot').digest()),
        ),
      ],
      [705, der.integer(160000)],
      [706, der.integer(202612)],
    ]),
  )
}

const KEY_DESCRIPTION = '1.3.6.1.4.1.11129.2.1.17'

/**
 * A chain as an Android phone's Keystore gives it for a new key: the key's certificate with its KeyDescription, signed by
 * the attestation key, its authority, and the root; each part to be made otherwise. Each certificate DER, base64url.
 */
export const androidChain = (options: {
  readonly key: Buffer
  readonly described: Described
  readonly root?: Issued
  /** Its attestation key provisioned by the phone's maker, as older phones' are: named by serial numbers, kept past its dates. */
  readonly factory?: boolean
  readonly authorityUntil?: number
  readonly brokenAt?: 'leaf' | 'authority'
  /** The KeyDescription on the attestation key's certificate too, as someone extending the chain would put it. */
  readonly describedAbove?: boolean
  /** When it is made, `NOW` unless said. */
  readonly at?: number
}) => {
  const at = options.at ?? NOW
  const top = options.root ?? root('Test attestation root')
  const authority = issue({
    name: name(options.factory === true ? 'c6047571d8f0d17c' : 'Droid CA2', options.factory === true ? 'serialNumber' : 'cn'),
    pair: pair(),
    issuer: top,
    ...(options.authorityUntil === undefined ? {} : { notAfter: options.authorityUntil }),
    ...(options.brokenAt === 'authority' ? { signer: pair('P-384').privateKey } : {}),
  })
  const description = keyDescription(options.described)
  const attestationKey = issue({
    name: name(options.factory === true ? 'f1c2' : 'TEE', options.factory === true ? 'serialNumber' : 'cn'),
    pair: pair(),
    issuer: authority,
    notBefore: at - 7 * 24 * 60 * 60_000,
    notAfter: options.factory === true ? at - 24 * 60 * 60_000 : at + 7 * 24 * 60 * 60_000,
    ...(options.describedAbove === true ? { extensions: [[KEY_DESCRIPTION, description]] } : {}),
  })
  // The key's own certificate, dated as keystores date it: from the epoch to 2048.
  const leaf = issue({
    name: name('Android Keystore Key'),
    pair: { privateKey: pair().privateKey, publicKey: options.key },
    issuer: attestationKey,
    serial: 1n,
    notBefore: 0,
    notAfter: Date.UTC(2048, 0, 1),
    extensions: [[KEY_DESCRIPTION, description]],
    ...(options.brokenAt === 'leaf' ? { signer: pair().privateKey } : {}),
  })
  return {
    chain: [leaf, attestationKey, authority, top].map((certificate) => certificate.der.toString('base64url')),
    root: top,
    attestationKey,
  }
}

// CBOR, as App Attest writes its attestation object.
const head = (major: number, n: number) =>
  n < 24
    ? Buffer.from([(major << 5) | n])
    : n < 256
      ? Buffer.from([(major << 5) | 24, n])
      : n < 65_536
        ? Buffer.from([(major << 5) | 25, n >> 8, n & 0xff])
        : Buffer.from([(major << 5) | 26, n >>> 24, (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff])
type CborValue = string | number | Buffer | ReadonlyArray<CborValue> | { readonly [key: string]: CborValue }
export const cbor = (value: CborValue): Buffer => {
  if (typeof value === 'number') return head(0, value)
  if (typeof value === 'string') return Buffer.concat([head(3, Buffer.byteLength(value)), Buffer.from(value, 'utf8')])
  if (Buffer.isBuffer(value)) return Buffer.concat([head(2, value.length), value])
  if (Array.isArray(value)) return Buffer.concat([head(4, value.length), ...value.map(cbor)])
  const entries = Object.entries(value as { readonly [key: string]: CborValue })
  return Buffer.concat([head(5, entries.length), ...entries.flatMap(([key, inner]) => [cbor(key), cbor(inner)])])
}

const sha256 = (...parts: ReadonlyArray<Uint8Array>) => {
  const hash = createHash('sha256')
  for (const part of parts) hash.update(part)
  return hash.digest()
}

/** What the iPhone's App Attest has attested, each part to be made otherwise. */
export interface AppAttesting {
  /** What it was asked to attest over: SHA-256 of the approval key and the enrollment's nonce, as Althar's app asks. */
  readonly clientDataHash: Buffer
  readonly appId?: string
  readonly counter?: number
  readonly aaguid?: 'production' | 'development'
  readonly root?: Issued
  /** The key's id as the app says it, where it isn't the attested key's. */
  readonly keyId?: Buffer
  readonly brokenAt?: 'credential'
}

/** An App Attest attestation of a new App Attest key, with that key's id, each base64url, as the iPhone sends them. */
export const appAttestation = (attesting: AppAttesting) => {
  const top = attesting.root ?? root('Test App Attestation Root')
  const intermediate = issue({ name: name('Test App Attestation CA 1'), pair: pair('P-384'), issuer: top })
  const credentialKey = pair()
  const point = credentialKey.publicKey.subarray(credentialKey.publicKey.length - 65)
  const keyId = sha256(point)
  const aaguid =
    attesting.aaguid === 'development'
      ? Buffer.from('appattestdevelop', 'ascii')
      : Buffer.concat([Buffer.from('appattest'), Buffer.alloc(7)])
  const counter = Buffer.alloc(4)
  counter.writeUInt32BE(attesting.counter ?? 0)
  const authData = Buffer.concat([
    sha256(Buffer.from(attesting.appId ?? '59A9XM7G7P.dev.althar.mobile', 'utf8')),
    Buffer.from([0x40]),
    counter,
    aaguid,
    Buffer.from([0, 32]),
    keyId,
    // The credential's public key, in COSE: read by nothing here, so only its shape.
    cbor({ '1': 2 }),
  ])
  const nonce = sha256(authData, attesting.clientDataHash)
  const credential = issue({
    name: name(keyId.toString('hex')),
    pair: credentialKey,
    issuer: intermediate,
    notBefore: NOW - 24 * 60 * 60_000,
    notAfter: NOW + 2 * 24 * 60 * 60_000,
    extensions: [['1.2.840.113635.100.8.2', der.sequence(der.explicit(1, der.octets(nonce)))]],
    ...(attesting.brokenAt === 'credential' ? { signer: pair('P-384').privateKey } : {}),
  })
  const object = cbor({
    fmt: 'apple-appattest',
    attStmt: { x5c: [credential.der, intermediate.der], receipt: Buffer.from('receipt') },
    authData,
  })
  return { attestation: [(attesting.keyId ?? keyId).toString('base64url'), object.toString('base64url')], root: top }
}

/** SHA-256 of an approval key's SubjectPublicKeyInfo and then the nonce's bytes, as Althar's iPhone app makes it. */
export const clientDataOf = (publicKey: string, nonce: string) =>
  sha256(Buffer.from(publicKey, 'base64url'), Buffer.from(nonce, 'base64url'))

/** An approval key, as a phone's keystore holds it. */
export const approvalKey = () => {
  const made = pair()
  return { ...made, base64url: made.publicKey.toString('base64url') }
}
