/*
 * A reader of DER, the encoding certificates and Android's key attestation are written in (X.690): an element's tag,
 * its length and its body, and the few kinds of value they hold. A tag and a length only in DER's one way of saying
 * them, never indefinite, and nothing after the element read. What doesn't read so fails with `DerError`.
 */

export class DerError extends Error {}

/** One element: its tag's class (0 universal, 1 application, 2 context-specific, 3 private) and number, and its bytes. */
export interface Der {
  readonly tagClass: number
  readonly constructed: boolean
  readonly tag: number
  /** The whole element, its tag and length included: what a signature over it covers. */
  readonly bytes: Uint8Array
  readonly body: Uint8Array
}

/** The universal tags read here. */
export const BOOLEAN = 0x01
export const INTEGER = 0x02
export const BIT_STRING = 0x03
export const OCTET_STRING = 0x04
export const NULL = 0x05
export const OBJECT_IDENTIFIER = 0x06
export const ENUMERATED = 0x0a
export const SEQUENCE = 0x10
export const SET = 0x11
export const UTC_TIME = 0x17
export const GENERALIZED_TIME = 0x18

const fail = (what: string): never => {
  throw new DerError(what)
}

/** The element at `at`, and where the next begins. */
const elementAt = (bytes: Uint8Array, at: number): { readonly der: Der; readonly end: number } => {
  let i = at
  const first = bytes[i++] ?? fail('No element')
  const tagClass = first >> 6
  const constructed = (first & 0x20) !== 0
  let tag = first & 0x1f
  if (tag === 0x1f) {
    // A tag of 31 or more, in base 128, most significant first: Android's authorization lists number theirs past 700.
    tag = 0
    for (;;) {
      const byte = bytes[i++] ?? fail('A tag runs past the end')
      if (tag === 0 && byte === 0x80) fail('A tag is not in its shortest form')
      tag = tag * 128 + (byte & 0x7f)
      if (tag > 0x1fffff) fail('A tag is too large')
      if ((byte & 0x80) === 0) break
    }
    if (tag < 0x1f) fail('A tag is not in its shortest form')
  }
  const lead = bytes[i++] ?? fail('No length')
  let length = lead
  if (lead === 0x80) fail('An indefinite length')
  if (lead > 0x80) {
    const count = lead & 0x7f
    if (count > 4) fail('A length is too large')
    length = 0
    for (let n = 0; n < count; n++) length = length * 256 + (bytes[i++] ?? fail('A length runs past the end'))
    if (length < 0x80 || (count > 1 && length < 256 ** (count - 1))) fail('A length is not in its shortest form')
  }
  const end = i + length
  if (end > bytes.length) fail('An element runs past the end')
  return { der: { tagClass, constructed, tag, bytes: bytes.subarray(at, end), body: bytes.subarray(i, end) }, end }
}

/** The one element `bytes` hold, with nothing after it. */
export const readDer = (bytes: Uint8Array): Der => {
  const { der, end } = elementAt(bytes, 0)
  if (end !== bytes.length) fail('Bytes after the element')
  return der
}

/** The elements a constructed one holds, in order. */
export const childrenOf = (der: Der): ReadonlyArray<Der> => {
  if (!der.constructed) fail('Not a constructed element')
  const children: Array<Der> = []
  for (let at = 0; at < der.body.length;) {
    const { der: child, end } = elementAt(der.body, at)
    children.push(child)
    at = end
  }
  return children
}

/** The element, as long as it is the universal one of that tag. */
export const expect = (der: Der | undefined, tag: number): Der => {
  if (der === undefined || der.tagClass !== 0 || der.tag !== tag) return fail(`Not the element expected (${tag})`)
  if (der.constructed !== (tag === SEQUENCE || tag === SET)) fail('An element constructed where it is primitive, or not')
  return der
}

/** What a SEQUENCE or SET holds. */
export const sequenceOf = (der: Der | undefined): ReadonlyArray<Der> => childrenOf(expect(der, SEQUENCE))
export const setOf = (der: Der | undefined): ReadonlyArray<Der> => childrenOf(expect(der, SET))

/** An INTEGER or ENUMERATED as a bigint, two's complement. */
export const bigIntegerOf = (der: Der | undefined, tag = INTEGER): bigint => {
  const { body } = expect(der, tag)
  // Not held to its shortest form: some phones' certificates write one longer, and what it says is the same.
  if (body.length === 0) fail('An empty integer')
  let value = 0n
  for (const byte of body) value = (value << 8n) | BigInt(byte)
  return (body[0]! & 0x80) !== 0 ? value - (1n << BigInt(body.length * 8)) : value
}

/** An INTEGER or ENUMERATED small enough to be a number. */
export const integerOf = (der: Der | undefined, tag = INTEGER): number => {
  const value = bigIntegerOf(der, tag)
  if (value > BigInt(Number.MAX_SAFE_INTEGER) || value < BigInt(Number.MIN_SAFE_INTEGER)) fail('An integer is too large')
  return Number(value)
}

export const booleanOf = (der: Der | undefined): boolean => {
  const { body } = expect(der, BOOLEAN)
  // Some keystores write true as 0x01 rather than DER's 0xff: either is true, as Google's own verifier reads it.
  if (body.length !== 1) fail('A boolean is not one byte')
  return body[0] !== 0
}

export const octetsOf = (der: Der | undefined): Uint8Array => expect(der, OCTET_STRING).body

/** A BIT STRING's bytes, whole bytes only, as a key or a signature is. */
export const bitsOf = (der: Der | undefined): Uint8Array => {
  const { body } = expect(der, BIT_STRING)
  if (body[0] !== 0) fail('A bit string with unused bits')
  return body.subarray(1)
}

/** An OBJECT IDENTIFIER in its dotted form. */
export const oidOf = (der: Der | undefined): string => {
  const { body } = expect(der, OBJECT_IDENTIFIER)
  if (body.length === 0) fail('An empty object identifier')
  const arcs: Array<number> = []
  let value = 0
  for (let i = 0; i < body.length; i++) {
    const byte = body[i]!
    if (value === 0 && byte === 0x80) fail('An object identifier is not in its shortest form')
    value = value * 128 + (byte & 0x7f)
    if (value > Number.MAX_SAFE_INTEGER / 128) fail('An object identifier is too large')
    if ((byte & 0x80) !== 0) continue
    if (arcs.length === 0) arcs.push(value < 80 ? Math.floor(value / 40) : 2, value < 80 ? value % 40 : value - 80)
    else arcs.push(value)
    value = 0
  }
  if ((body[body.length - 1]! & 0x80) !== 0) fail('An object identifier runs past its end')
  return arcs.join('.')
}

/** A UTCTime or GeneralizedTime, in UTC, as milliseconds since the epoch: what a certificate's validity says. */
export const timeOf = (der: Der | undefined): number => {
  if (der === undefined || der.tagClass !== 0 || der.constructed) return fail('Not a time')
  const text = new TextDecoder().decode(der.body)
  const parts =
    der.tag === UTC_TIME
      ? /^(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})Z$/.exec(text)
      : der.tag === GENERALIZED_TIME
        ? /^(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})Z$/.exec(text)
        : null
  if (parts === null) return fail('Not a time in UTC')
  const [year, month, day, hour, minute, second] = parts.slice(1).map(Number) as [number, number, number, number, number, number]
  // UTCTime's two digits are 1950 to 2049 (RFC 5280, 4.1.2.5.1).
  const fullYear = der.tag === UTC_TIME ? (year < 50 ? 2000 + year : 1900 + year) : year
  const at = Date.UTC(fullYear, month - 1, day, hour, minute, second)
  const back = new Date(at)
  if (back.getUTCMonth() !== month - 1 || back.getUTCDate() !== day || hour > 23 || minute > 59 || second > 59) fail('Not a real time')
  return at
}

/** An explicitly tagged element's inner one: `[n] EXPLICIT`, as context-specific. */
export const explicitOf = (der: Der, tag: number): Der => {
  if (der.tagClass !== 2 || der.tag !== tag || !der.constructed) return fail(`Not the tagged element expected ([${tag}])`)
  const [inner, ...more] = childrenOf(der)
  if (inner === undefined || more.length > 0) fail('A tagged element holds other than one element')
  return inner!
}
