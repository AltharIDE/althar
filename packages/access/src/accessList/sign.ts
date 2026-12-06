import { call } from '../rules/rules'
import type { AccessList } from './list'

/**
 * The cloud signs each access list with an Ed25519 key; a home verifies it with the public keys it was given at
 * enrolment, by key id, so a key can be rotated with the old one still accepted for a while. The signature covers a
 * canonical encoding of the list (keys sorted, no spaces), so the same list always signs to the same bytes. Both are
 * the Rust's (core/src/sign.rs), which the cloud signs with.
 */

export interface SignedAccessList {
  /** `key_` and 32 lowercase hex digits. */
  readonly keyId: string
  /** Unpadded base64url Ed25519 signature over `canonical(list)`, domain-separated. */
  readonly signature: string
  readonly list: AccessList
}

/** A JSON value with object keys sorted at every depth, byte for byte as `JSON.stringify` writes it. Arrays keep their order. */
export const canonical = (value: unknown): string => call<string>('canonical', { value })

/**
 * Ed25519 keys as their raw 32 bytes, unpadded base64url, the way client keys already travel. Throws for a key that
 * isn't one, or a public key that isn't the private key's own.
 */
export const signAccessList = (
  list: AccessList,
  key: { readonly id: string; readonly privateKey: string; readonly publicKey: string },
): SignedAccessList => call<SignedAccessList>('sign', { list, key })

export type ListRefusal =
  | 'malformed'
  | 'unknown_key'
  | 'bad_signature'
  | 'other_home'
  | 'other_organization'
  | 'older'
  | 'expired'
  | 'newer_catalog'

export type ListCheck = { readonly ok: true; readonly list: AccessList } | { readonly ok: false; readonly reason: ListRefusal }

export interface Expected {
  readonly home: string
  /** The organization this home serves, once it has one; a first list may set it. */
  readonly organization?: string
  /** The revision of the list the home holds now, if any. A list must be newer to replace it. */
  readonly revision?: number
  /** Trusted public keys by id. */
  readonly keys: ReadonlyMap<string, string>
  readonly now: number
}

/** What a home runs before keeping a list: the signature, then that it is for this home, newer, unexpired and readable. */
export const verifyAccessList = (input: unknown, expected: Expected): ListCheck => {
  // What JSON can't carry (a cycle, a bigint, nothing at all) is no signed list.
  let readable: unknown
  try {
    readable = JSON.parse(JSON.stringify(input) ?? 'null')
  } catch {
    return { ok: false, reason: 'malformed' }
  }
  return call<ListCheck>('verify', { input: readable, expected: { ...expected, keys: [...expected.keys] } })
}
