import type { Fetch } from '@althar/connectors'
import { Clock, Effect, type Scope } from 'effect'

import type { BackgroundService } from '../../kit/background/background'

/*
 * Google's revocation status list of Android's attestation keys (developer.android.com/privacy-and-security/
 * security-key-attestation, "Certificate revocation status list"): the serial numbers of the certificates it no longer
 * vouches for, revoked or suspended. ADR-119 has the workspace refresh it only where it reaches the internet already, and
 * never make an enrollment wait on it: an enrollment the owner's window begins asks for it, the phone answers it moments
 * later, and is checked against the list read by then, or the last one read, or none where none was ever read.
 */

const STATUS = 'https://android.googleapis.com/attestation/status'
/** How long a list read is kept as fresh: what its Cache-Control says (a day, now), between an hour and a day. */
const LEAST = 60 * 60_000
const MOST = 24 * 60 * 60_000
/** Far more than the list is (190 KB, now): one larger is not Google's. */
const LARGEST = 16 * 1024 * 1024

export interface Revocations {
  /** Reads the list again where it is old, in the background: an enrollment is coming. */
  readonly freshen: Effect.Effect<void>
  /** Which of these serial numbers the list read last names, and when it was read, or null where none was. */
  readonly revoked: (serials: ReadonlyArray<string>) => { readonly revoked: ReadonlyArray<string>; readonly readAt: number | null }
}

/** The serial numbers a list names, or none where it isn't one. */
export const revokedIn = (body: unknown): ReadonlySet<string> | undefined => {
  if (typeof body !== 'object' || body === null) return undefined
  const { entries } = body as { readonly entries?: unknown }
  if (typeof entries !== 'object' || entries === null || Array.isArray(entries)) return undefined
  const serials = new Set<string>()
  for (const [serial, entry] of Object.entries(entries)) {
    const status = (entry as { readonly status?: unknown } | null)?.status
    // Every entry is one it doesn't vouch for, revoked or suspended: an entry of another status is kept as one too.
    if (/^[0-9a-f]+$/.test(serial) && status !== undefined) serials.add(serial)
  }
  return serials
}

/** Google's list, read with `fetch` in the background through `background`, in `scope`. */
export const revocationsOf = (fetch: Fetch, background: BackgroundService, scope: Scope.Scope): Revocations => {
  let held: { readonly serials: ReadonlySet<string>; readonly readAt: number; readonly until: number } | undefined
  let reading = false
  const read = Effect.gen(function* () {
    const fresh = yield* Effect.tryPromise(async () => {
      const response = await fetch(STATUS, { signal: AbortSignal.timeout(20_000) })
      if (!response.ok) throw new Error(`Google’s revocation list answered ${response.status}.`)
      const text = await response.text()
      if (text.length > LARGEST) throw new Error('Google’s revocation list is too large.')
      const serials = revokedIn(JSON.parse(text))
      if (serials === undefined) throw new Error('Google’s revocation list is not one.')
      const age = /max-age=(\d+)/.exec(response.headers.get('cache-control') ?? '')
      return { serials, keep: Math.min(MOST, Math.max(LEAST, age === null ? MOST : Number(age[1]) * 1000)) }
    })
    const at = yield* Clock.currentTimeMillis
    held = { serials: fresh.serials, readAt: at, until: at + fresh.keep }
    yield* Effect.logInfo('Read Google’s attestation revocation list', { revoked: fresh.serials.size })
  }).pipe(
    Effect.catchCause((cause) =>
      Effect.logWarning('Could not read Google’s attestation revocation list; going on with the last read', cause),
    ),
    Effect.ensuring(Effect.sync(() => (reading = false))),
  )
  return {
    freshen: Effect.gen(function* () {
      const at = yield* Clock.currentTimeMillis
      if (reading || (held !== undefined && at < held.until)) return
      reading = true
      yield* background.fork('AndroidRevocations.read', read, scope)
    }),
    revoked: (serials) => {
      const list = held
      return { revoked: list === undefined ? [] : serials.filter((serial) => list.serials.has(serial)), readAt: list?.readAt ?? null }
    },
  }
}
