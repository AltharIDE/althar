import { randomBytes } from 'node:crypto'
import { join } from 'node:path'
import type { Duplex } from 'node:stream'

import { type ApiError, codedError, RELAY_DOMAIN } from '@althar/contracts'
import type { Host } from '@althar/runtime/host'
import { readPrivate, writePrivate } from '@althar/runtime/privateFiles'
import { type RelayKey, relayKey, type RelayLinkEvent } from '@althar/transport-node'
import { Duration, Effect, Exit, Fiber, Scope, Stream } from 'effect'
import { said } from '../startup/language'
import type { TlsToServe } from './phones'

/*
 * Reach this computer from anywhere (Settings › Your account): phones and other computers reach This Mac's workspace
 * through Althar's relay when they're away from its network. Signing in turns it on, unless the person turned it off;
 * it is free with an account. This computer makes its relay key once and keeps it, registers it with the person's
 * account, and links with the pass Althar Cloud signs for it, renewed as the link asks. The relayed door uses the same
 * certificate and key phones pinned pairing, so nothing changes for a phone but its route.
 *
 * What stands in its way is said, never only logged: signed out (the pass lapsed with the sign-in, or this computer was
 * unlinked elsewhere), the cloud or the relay unreached (it keeps trying), refused, or another computer linked with a
 * copy of this one's key, which a new key shuts out. None of it touches the workspace's own network.
 */

/**
 * What the cloud answered: its body when it took the call; the reason it refused one, null for one it couldn't reach;
 * and the HTTP status it answered with, where it answered.
 */
export type CloudAnswer =
  | { readonly ok: true; readonly body: unknown }
  | { readonly ok: false; readonly reason: string | null; readonly status?: number | null | undefined }

/** How this computer asks Althar Cloud for its relay pass, as the person signed in here. */
export interface RelayCloud {
  /** Who is signed in here, by their account, so a pass can be asked for; null where no one is. */
  readonly who: Effect.Effect<string | null>
  /** Registers this computer's relay key with the person's account, or replaces the one it had (PUT …/relay-key). */
  readonly registerKey: (workspaceId: string, publicKey: string) => Effect.Effect<CloudAnswer>
  /** A pass for this computer's current relay key, or its renewal (POST …/relay-pass). */
  readonly pass: (workspaceId: string) => Effect.Effect<CloudAnswer>
  /** A word each time the account here changes: signing in or out, and edits to the person's profile too. */
  readonly changes: Stream.Stream<void>
  /** Which session is kept here: a number that moves with a new sign-in or a sign-out, never a renewal or an edit. */
  readonly session: Effect.Effect<number>
}

/**
 * The relay's cloud on the person's session here (`Host.cloud`): althar-cloud's routes for a person's own computer,
 * `PUT /api/me/computers/{workspace}/relay-key` and `POST /api/me/computers/{workspace}/relay-pass`.
 */
export const relayCloudOf = (cloud: Host['cloud']): RelayCloud => ({
  who: cloud.who,
  registerKey: (workspaceId, key) => cloud.authorized(`/me/computers/${workspaceId}/relay-key`, { method: 'PUT', body: { key } }),
  pass: (workspaceId) => cloud.authorized(`/me/computers/${workspaceId}/relay-pass`, { method: 'POST' }),
  changes: cloud.changes,
  session: cloud.session,
})

type Standing = Parameters<Host['relayStands']>[0]
type RelayHost = Pick<Host, 'workspaceId' | 'relay' | 'relayStands' | 'serveRelay'>

/** The certificate and key phones pinned, as `phones.ts` keeps them. */
export interface RelayTls {
  readonly certificate: string
  readonly key: string
}

const SETTING = 'relay.json'
const KEY = 'relay-key.json'
/** How long it waits before asking the cloud again after it couldn't reach it, at first and at most. */
const RETRY_FIRST = Duration.seconds(5)
const RETRY_MOST = Duration.minutes(5)
const PAUSED_AGAIN = Duration.hours(1)

/** What is kept of the relay: whether the person wants it (unsaid: on, as signing in turns it on), and whether it ever linked. */
interface Kept {
  readonly on?: boolean
  readonly linked?: boolean
  /** The relay key the account has, once registered. */
  readonly registered?: string
}

const readJson = (path: string) =>
  Effect.promise(async () => {
    const bytes = await readPrivate(path, 64 * 1024).catch(() => null)
    if (bytes === null) return undefined
    try {
      return JSON.parse(bytes.toString('utf8')) as unknown
    } catch {
      return undefined
    }
  })

export const readKept = (profile: string) =>
  readJson(join(profile, SETTING)).pipe(
    Effect.map((value): Kept => {
      if (typeof value !== 'object' || value === null) return {}
      const field = (name: string) => Reflect.get(value, name)
      const on = field('on')
      const linked = field('linked')
      const registered = field('registered')
      return {
        ...(typeof on === 'boolean' ? { on } : {}),
        ...(linked === true ? { linked } : {}),
        ...(typeof registered === 'string' ? { registered } : {}),
      }
    }),
  )

const keep = (profile: string, kept: Kept) =>
  Effect.tryPromise({
    try: async () => {
      if (!(await writePrivate(join(profile, SETTING), JSON.stringify(kept), true))) throw new Error('not written')
    },
    catch: (): ApiError => codedError({ _tag: 'RelayRefused', why: 'unsaved' }),
  })

/** This computer's relay key: made once and kept, or made anew where asked (`fresh`), its seed a private file. */
export const relayKeyFor = (profile: string, fresh = false) =>
  Effect.gen(function* () {
    const kept = fresh ? undefined : yield* readJson(join(profile, KEY))
    const seed = typeof kept === 'object' && kept !== null ? Reflect.get(kept, 'seed') : undefined
    if (typeof seed === 'string') {
      const bytes = Buffer.from(seed, 'base64url')
      const read = yield* Effect.try(() => relayKey(bytes)).pipe(Effect.orElseSucceed(() => null))
      bytes.fill(0)
      if (read !== null) return read
    }
    const made = randomBytes(32)
    const key = relayKey(made)
    yield* Effect.tryPromise({
      try: async () => {
        if (!(await writePrivate(join(profile, KEY), JSON.stringify({ seed: made.toString('base64url') }), true)))
          throw new Error('not written')
      },
      catch: (): ApiError => codedError({ _tag: 'RelayRefused', why: 'key' }),
    }).pipe(Effect.ensuring(Effect.sync(() => made.fill(0))))
    return key
  })

/**
 * What a refusal from the cloud means for the relay (althar-cloud's `/api/me/computers/{workspace}/…`): never linked, or the
 * account lost its key (register it); the key is another computer's (a fresh one); signed out (401); this computer
 * removed from the account (`home_removed`); linked to another person's account (`not_found`, which no one else can
 * take over); the account erased while it asked (`unknown_actor`); too many of its computers linked, or keys replaced
 * today; new keys paused for everyone a while (`key_changes_paused`, which clears by itself: tried again, as a cloud
 * unreached is); or refused for another reason. A cloud that can't be reached, fails (5xx) or asks it to slow down (429)
 * is asked again, by its status whatever reason it gave (`status_…` where it gave none): none of those is a refusal.
 */
type Meant = Standing | 'retry' | 'paused' | 'register' | 'fresh'
const failed = (status: number | null | undefined) => status !== null && status !== undefined && (status === 429 || status >= 500)
const refusedAs = ({ reason, status }: { readonly reason: string | null; readonly status?: number | null | undefined }): Meant => {
  if (failed(status)) return 'retry'
  if (reason === null || reason === 'unreachable' || reason === 'status_429' || /^status_5\d\d$/.test(reason)) return 'retry'
  if (reason === 'key_changes_paused') return 'paused'
  if (reason === 'no_relay_key') return 'register'
  if (reason === 'key_used') return 'fresh'
  if (reason === 'unauthenticated' || reason === 'signed_out' || reason === 'status_401')
    return { on: true, state: 'signed_out', why: 'lapsed' }
  if (reason === 'home_removed' || reason === 'unknown_actor') return { on: true, state: 'signed_out', why: 'removed' }
  if (reason === 'too_many_computers') return { on: true, state: 'stopped', problem: said().relay.tooManyComputers }
  if (reason === 'too_many_key_changes') return { on: true, state: 'stopped', problem: said().relay.tooManyKeys }
  if (reason === 'not_found') return { on: true, state: 'stopped', problem: said().relay.anotherAccount }
  return { on: true, state: 'stopped', problem: said().relay.refused }
}
const refusedStanding = (): Standing => ({ on: true, state: 'stopped', problem: said().relay.refused })

/** How a link's event leaves the relay standing, where it changes it. */
export const standingOn = (event: RelayLinkEvent): Standing | 'copied' | null => {
  switch (event.type) {
    case 'linked':
    case 'renewed':
      return { on: true, state: 'on' }
    case 'lost':
    case 'draining':
      return { on: true, state: 'connecting' }
    case 'unreachable':
      return { on: true, state: 'connecting', problem: said().relay.relayUnreached }
    case 'displaced':
      return 'copied'
    default:
      return null
  }
}

/**
 * Lets a window switch the relay (Host.relay), and runs it while it's wanted and someone is signed in here. Without a
 * cloud to ask (no account in this build), nothing is offered: the window shows no relay.
 */
export const relayIn = (
  profile: string,
  host: RelayHost,
  cloud: RelayCloud | undefined,
  tls: Effect.Effect<RelayTls, ApiError>,
  software: string,
  /** The workspace's worker port, for a worker that comes through the relay by the workspace's w- name: none until it opens. */
  workers?: () => ((connection: Duplex, verified: () => void) => void) | null,
) =>
  Effect.gen(function* () {
    if (cloud === undefined) return unrelayed
    let kept = yield* readKept(profile)
    // The link and whatever it runs, while the relay is up: closed as it's turned off, signed out of or given a new key.
    let open: Scope.Closeable | undefined
    let attempt: Fiber.Fiber<void> | undefined
    /** The relay as served, while it is, and the certificate its door serves: given the phones' as it is made again. */
    let served: Effect.Success<ReturnType<RelayHost['serveRelay']>> | undefined
    let installed: string | undefined
    let standing: Standing = { on: false, state: 'off' }
    // Who it runs for, and on which session: a change to the account that leaves both as they were (a profile's edit, a
    // new picture) leaves it be.
    let signedAs: string | null = null
    let signedOn = 0
    const outer = yield* Scope.Scope

    const stand = (next: Standing) =>
      Effect.suspend(() => {
        standing = next
        return host.relayStands(next)
      })
    const remember = (next: Kept) =>
      Effect.suspend(() => {
        kept = next
        return keep(profile, next).pipe(Effect.catch((error) => Effect.logWarning('The relay’s setting could not be kept', error.message)))
      })
    const close = Effect.suspend(() => {
      const was = open
      const running = attempt
      open = undefined
      served = undefined
      installed = undefined
      attempt = undefined
      return Effect.andThen(
        running === undefined ? Effect.void : Fiber.interrupt(running),
        was === undefined ? Effect.void : Scope.close(was, Exit.void),
      )
    })

    /**
     * The pass, from the cloud, and the key it is for: registered first where the account doesn't have it yet, again
     * where the account lost it, and a fresh one where the cloud says this one is another computer's. Each once.
     */
    const passFor = (
      given: RelayKey,
    ): Effect.Effect<{ readonly pass: unknown; readonly key: RelayKey } | Standing | 'retry' | 'paused', ApiError> =>
      Effect.gen(function* () {
        let key = given
        const register = Effect.gen(function* () {
          for (let tries = 0; tries < 2; tries += 1) {
            const answer = yield* cloud.registerKey(host.workspaceId, key.publicKey)
            if (answer.ok) {
              yield* remember({ ...kept, registered: key.publicKey })
              return true as const
            }
            const meant = refusedAs(answer)
            if (meant === 'fresh' && tries === 0) {
              key = yield* relayKeyFor(profile, true)
              continue
            }
            return meant === 'register' || meant === 'fresh' ? refusedStanding() : meant
          }
          return refusedStanding()
        })
        if (kept.registered !== key.publicKey) {
          const registered = yield* register
          if (registered !== true) return registered
        }
        for (let tries = 0; tries < 2; tries += 1) {
          const answer = yield* cloud.pass(host.workspaceId)
          if (answer.ok) return { pass: answer.body, key }
          const meant = refusedAs(answer)
          if ((meant === 'register' || meant === 'fresh') && tries === 0) {
            if (meant === 'fresh') key = yield* relayKeyFor(profile, true)
            yield* remember({ ...kept, registered: undefined })
            const registered = yield* register
            if (registered !== true) return registered
            continue
          }
          return meant === 'register' || meant === 'fresh' ? refusedStanding() : meant
        }
        return refusedStanding()
      })

    /** Gets a pass and links, trying again while the cloud can't be reached; stands as it goes. */
    const link = (fresh: boolean) =>
      Effect.gen(function* () {
        yield* stand({ on: true, state: 'connecting' })
        const made = yield* relayKeyFor(profile, fresh)
        if (fresh) yield* remember({ ...kept, registered: undefined })
        let wait = RETRY_FIRST
        let got: { readonly pass: unknown; readonly key: RelayKey } | undefined
        while (got === undefined) {
          const answer = yield* passFor(made)
          if (answer === 'retry' || answer === 'paused') {
            yield* stand({
              on: true,
              state: 'connecting',
              problem: answer === 'paused' ? said().relay.keysPaused : said().relay.cloudUnreached,
            })
            // Paused new keys clear as revoked passes age out, over days: asked again each hour, not each few minutes.
            yield* Effect.sleep(answer === 'paused' ? PAUSED_AGAIN : wait)
            wait = Duration.min(Duration.times(wait, 2), RETRY_MOST)
            continue
          }
          if ('state' in answer) return yield* stand(answer)
          got = answer
        }
        const certificate = yield* tls
        const scope = yield* Scope.make()
        open = scope
        served = yield* host
          .serveRelay({
            certificate: Buffer.from(certificate.certificate),
            key: Buffer.from(certificate.key),
            domain: RELAY_DOMAIN,
            relayKey: got.key,
            pass: got.pass,
            software,
            ...(workers === undefined ? {} : { workers }),
            // Each renewal the link asks for, from the cloud; where it's refused, the relay stands as that says.
            renewal: cloud.pass(host.workspaceId).pipe(
              Effect.flatMap((answer): Effect.Effect<unknown, string> => {
                if (answer.ok) return Effect.succeed(answer.body)
                const meant = refusedAs(answer)
                return typeof meant === 'object' ? Effect.andThen(stand(meant), Effect.fail(meant.state)) : Effect.fail(meant)
              }),
            ),
            report: (event) =>
              Effect.gen(function* () {
                yield* Effect.logInfo('Relay', event.type)
                const next = standingOn(event)
                if (next === null) return
                if (next === 'copied') {
                  // Another computer holds this key: linking again would only displace it back and forth. It waits for a new key.
                  yield* stand({ on: true, state: 'copied' })
                  yield* Effect.forkIn(close, outer)
                  return
                }
                if (next.state === 'on' && kept.linked !== true) yield* remember({ ...kept, linked: true })
                yield* stand(next)
              }),
          })
          .pipe(
            Scope.provide(scope),
            Effect.catch((error) => Effect.as(stand({ on: true, state: 'stopped', problem: error.message }), undefined)),
          )
        if (served !== undefined) installed = certificate.certificate
      }).pipe(Effect.catch((error) => stand({ on: true, state: 'stopped', problem: error.message })))

    /** As it should stand now: off, signed out, or linking. */
    const run = (fresh = false) =>
      Effect.gen(function* () {
        yield* close
        signedAs = yield* cloud.who
        signedOn = yield* cloud.session
        if (kept.on === false) return yield* stand({ on: false, state: 'off' })
        if (signedAs === null)
          return yield* stand(kept.linked === true ? { on: true, state: 'signed_out', why: 'lapsed' } : { on: true, state: 'signed_out' })
        attempt = yield* Effect.forkIn(link(fresh), outer)
      })

    yield* host.relay(
      {
        set: (on) =>
          Effect.gen(function* () {
            yield* keep(profile, { ...kept, on })
            kept = { ...kept, on }
            yield* run()
          }),
        newKey: run(true),
      },
      standing,
    )
    yield* run()
    // Signing in turns it on, where wanted; signing out stops it, and says so; another account takes it over. An edit to
    // the person's profile isn't any of those: the link, and whoever is reaching this computer through it, stay, even
    // where the cloud has refused its renewal and its pass runs out in time. Stood signed out by the cloud (the sign-in
    // here lapsed, or this computer was unlinked) or refused, a new sign-in as the same person is what mends it: it asks
    // again, on that session. A new sign-in otherwise leaves a link that's up as it is.
    const mendable = () => standing.on && (standing.state === 'signed_out' || standing.state === 'stopped')
    yield* Effect.forkIn(
      Stream.runForEach(cloud.changes, () =>
        Effect.gen(function* () {
          const now = yield* cloud.who
          const on = yield* cloud.session
          if (now !== signedAs || (now !== null && on !== signedOn && mendable())) return yield* run()
          signedOn = on
        }),
      ),
      outer,
    )
    yield* Effect.addFinalizer(() => close)
    // A certificate it missed, opening as it was made, or failed to take, it takes as the home looks next.
    const serving: TlsToServe = (current) =>
      Effect.suspend(() => {
        const relay = served
        if (relay === undefined || installed === current.certificate) return Effect.void
        return relay
          .useCertificate({ certificate: Buffer.from(current.certificate), key: Buffer.from(current.key) })
          .pipe(Effect.tap(() => Effect.sync(() => void (served === relay && (installed = current.certificate)))))
      }).pipe(Effect.catch((error) => Effect.logWarning('The relay is not served the certificate made again', error.message)))
    return { serving }
  })

/** Without a relay, nothing to give a certificate made again. */
const unrelayed: { readonly serving: TlsToServe } = { serving: () => Effect.void }
