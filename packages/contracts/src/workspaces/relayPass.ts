import { Schema } from 'effect'

import { WorkspaceId, ProjectOwner } from './identities'
import { RelayRegion } from './relayNames'

/*
 * A relay pass (apps/relay/PROTOCOL.md, section 5): Althar Cloud's signed
 * statement that a workspace may hold its relay names, with the key its link
 * proves. The workspace doesn't check the cloud's signature, the relay does; the
 * workspace checks that a pass is for itself and its key, and unexpired, before
 * it links with it, and sends it on exactly as it was given.
 */

/**
 * JSON with object keys sorted by UTF-16 code unit at every depth, no
 * whitespace, and values as JSON.stringify writes them: the bytes a pass's
 * signature covers, the same encoding as @althar/access's signed lists.
 */
export const canonicalJson = (value: unknown): string => {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(',')}]`
  if (value !== null && typeof value === 'object')
    return `{${Object.entries(value)
      .filter(([, inner]) => inner !== undefined)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([key, inner]) => `${JSON.stringify(key)}:${canonicalJson(inner)}`)
      .join(',')}}`
  return JSON.stringify(value)
}

/** An instant as the protocol writes every one (PROTOCOL.md 3.1): UTC, whole seconds or three places of them. */
const Instant = Schema.String.check(Schema.isPattern(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{3})?Z$/))

export const RelayPass = Schema.Struct({
  v: Schema.Literal(1),
  home: WorkspaceId,
  /** The relay key's public half: 32 raw Ed25519 bytes, unpadded base64url. */
  key: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{43}$/)),
  owner: ProjectOwner,
  /** Where the workspace may link, in the order its clients try them. */
  regions: Schema.Array(RelayRegion).check(Schema.isMinLength(1), Schema.isMaxLength(8)),
  serial: Schema.String.check(Schema.isPattern(/^(?:0|[1-9][0-9]{0,19})$/)),
  issuedAt: Instant,
  notBefore: Instant,
  notAfter: Instant,
})
export type RelayPass = typeof RelayPass.Type

export const SignedRelayPass = Schema.Struct({
  pass: RelayPass,
  /** Opaque: the relay compares it, and reads nothing into its form. `rk_<32 hex>` is Althar Cloud's choice, not a rule. */
  kid: Schema.String.check(Schema.isPattern(/^[\x20-\x7e]{1,256}$/)),
  sig: Schema.String.check(Schema.isPattern(/^[A-Za-z0-9_-]{86}$/)),
})
export type SignedRelayPass = typeof SignedRelayPass.Type

/** A pass lasts 72 hours, and the workspace asks for a new one every 12 (PROTOCOL.md, section 5). */
export const RELAY_PASS_RENEWAL = 12 * 60 * 60_000

/** What the cloud signs: this, then the pass in canonical JSON, as UTF-8. */
export const RELAY_PASS_DOMAIN = 'althar.relay-pass.v1\n'
export const relayPassSigningInput = (pass: unknown): string => RELAY_PASS_DOMAIN + canonicalJson(pass)

export type RelayPassRefusal = 'malformed' | 'other_workspace' | 'other_key' | 'expired'

export type RelayPassRead =
  | {
      readonly ok: true
      readonly signed: SignedRelayPass
      /** When it was issued, starts and ends, in ms since the epoch. */
      readonly issuedAt: number
      readonly notBefore: number
      readonly notAfter: number
    }
  | { readonly ok: false; readonly reason: Exclude<RelayPassRefusal, 'expired'> }

/** A pass read for this workspace and this key, whenever it is for: what a workspace loads, and takes as a renewal. */
export const readRelayPass = (input: unknown, expected: { readonly home: string; readonly key: string }): RelayPassRead => {
  const decoded = Schema.decodeUnknownOption(SignedRelayPass)(input)
  if (decoded._tag === 'None') return { ok: false, reason: 'malformed' }
  const { pass } = decoded.value
  const issuedAt = Date.parse(pass.issuedAt)
  const notBefore = Date.parse(pass.notBefore)
  const notAfter = Date.parse(pass.notAfter)
  if (
    new Set(pass.regions).size !== pass.regions.length ||
    !Number.isFinite(issuedAt) ||
    !Number.isFinite(notBefore) ||
    !Number.isFinite(notAfter) ||
    notBefore >= notAfter ||
    issuedAt >= notAfter
  )
    return { ok: false, reason: 'malformed' }
  if (pass.home !== expected.home) return { ok: false, reason: 'other_workspace' }
  if (pass.key !== expected.key) return { ok: false, reason: 'other_key' }
  return { ok: true, signed: decoded.value, issuedAt, notBefore, notAfter }
}

export type RelayPassCheck = RelayPassRead | { readonly ok: false; readonly reason: 'expired' }

/**
 * What a workspace checks before it links with a pass: that it reads, is for this
 * workspace and this key, and hasn't ended. A pass holds while notBefore ≤ now <
 * notAfter, as the relay holds it; one that hasn't started yet passes here,
 * and the link waits for it.
 */
export const checkRelayPass = (
  input: unknown,
  expected: { readonly home: string; readonly key: string; readonly now: number },
): RelayPassCheck => {
  const read = readRelayPass(input, expected)
  return read.ok && expected.now >= read.notAfter ? { ok: false, reason: 'expired' } : read
}
