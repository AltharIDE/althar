/*
 * A reader of CBOR (RFC 8949), as Apple's App Attest writes its attestation object: integers, byte and text strings,
 * arrays, maps and the simple values, each of a length said before it. Nothing else is read: no indefinite lengths,
 * tags or floats, and nothing after the value read. What doesn't read so fails with `CborError`.
 */

export class CborError extends Error {}

/** A value read: a map's keys are its integers and texts. */
export type Cbor = number | string | boolean | null | undefined | Uint8Array | ReadonlyArray<Cbor> | ReadonlyMap<number | string, Cbor>

/** How deep values may nest, and how many an array or map may hold: far past what an attestation needs. */
const DEPTH = 16
const MOST = 1024

const fail = (what: string): never => {
  throw new CborError(what)
}

export const readCbor = (bytes: Uint8Array): Cbor => {
  let at = 0
  const byte = () => bytes[at++] ?? fail('The value runs past the end')
  const argument = (info: number): number => {
    if (info < 24) return info
    const count = info === 24 ? 1 : info === 25 ? 2 : info === 26 ? 4 : info === 27 ? 8 : fail('An indefinite length, or none')
    let value = 0
    for (let i = 0; i < count; i++) value = value * 256 + byte()
    if (value > Number.MAX_SAFE_INTEGER) fail('A number is too large')
    return value
  }
  const take = (length: number) => {
    if (at + length > bytes.length) fail('A string runs past the end')
    const taken = bytes.subarray(at, at + length)
    at += length
    return taken
  }
  const value = (depth: number): Cbor => {
    if (depth > DEPTH) fail('Values nest too deep')
    const first = byte()
    const major = first >> 5
    const info = first & 0x1f
    switch (major) {
      case 0:
        return argument(info)
      case 1:
        return -1 - argument(info)
      case 2:
        return take(argument(info))
      case 3:
        return new TextDecoder('utf-8', { fatal: true }).decode(take(argument(info)))
      case 4: {
        const length = argument(info)
        if (length > MOST) fail('An array is too long')
        return Array.from({ length }, () => value(depth + 1))
      }
      case 5: {
        const length = argument(info)
        if (length > MOST) fail('A map is too long')
        const map = new Map<number | string, Cbor>()
        for (let i = 0; i < length; i++) {
          const key = value(depth + 1)
          if (typeof key !== 'number' && typeof key !== 'string') fail('A map key is not an integer or a text')
          if (map.has(key as number | string)) fail('A map key comes twice')
          map.set(key as number | string, value(depth + 1))
        }
        return map
      }
      case 7:
        return info === 20
          ? false
          : info === 21
            ? true
            : info === 22
              ? null
              : info === 23
                ? undefined
                : fail('A float or another simple value')
      default:
        return fail('A tag')
    }
  }
  const read = value(0)
  if (at !== bytes.length) fail('Bytes after the value')
  return read
}

/** A value as a map, as long as it is one. */
export const mapOf = (value: Cbor | undefined): ReadonlyMap<number | string, Cbor> => (value instanceof Map ? value : fail('Not a map'))
