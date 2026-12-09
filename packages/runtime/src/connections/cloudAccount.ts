import { createPrivateKey, generateKeyPairSync, type KeyObject, sign } from 'node:crypto'

import {
  CLOUD_PROVIDERS,
  type CloudAccount as CloudAccountWire,
  type CloudPerson,
  type CloudPlace,
  type CloudProvider,
  type CloudSignInState,
  type CloudSignInWays,
} from '@althar/contracts'
import type { Fetch } from '@althar/connectors'
import { Clock, Context, Duration, Effect, Fiber, Layer, Schema, Scope, Semaphore, Stream } from 'effect'

import { Background } from '../kit/background/background'
import { listeners } from '../kit/background/listeners'
import { RuntimeConfig } from '../store/instance/config'
import { Live } from '../store/instance/live'
import { Secrets } from './secrets'

/*
 * This computer's Althar account, in Althar Cloud (the cloud's sign-in, direction C). The app leads: it asks the cloud
 * for a short code on this computer's device key, shows it, and opens the code's page in the person's browser, where
 * they sign in and only confirm the same code; the app polls until they have, each poll signed by the key, and is
 * given a session bound to it (RFC 8628's device grant, signed). Nothing of a project is sent: signing in uploads
 * nothing, and no account is needed.
 *
 * The device key never leaves this computer: its private half is a secret, as the session's tokens are, and who is
 * signed in is kept beside them, so the window reads the account at once, with no call to the cloud. One sign-in at a
 * time: starting another stops the one before.
 *
 * Signed in, the account is the person's to change from here: their name, handle and picture, the ways they sign in,
 * where they're signed in, and deleting it. Each call is made with the session's access token, which lasts ten
 * minutes: one about to end is renewed first by its refresh token, signed by the device key, and the refresh token
 * the cloud gives back is kept in its place. A refresh token works once, so renewing is one at a time. While signed
 * in, who they are is read again every quarter of an hour and as the runtime starts, which keeps the sign-in from
 * running out while Althar is used, and finds out when it ended elsewhere: signed out from another device, this
 * computer removed, or the account gone; or ran out, unused for thirty days. Either way this computer is signed out,
 * says why, and keeps who it was, until the person signs in again or signs out themselves. The window hears of each
 * change on the feed, with nothing of the account in it, and reads the account again.
 *
 * A call is bound to the session it was made on: a sign-in that replaced it meanwhile (signing in again, as proof, or
 * to another account) is never renewed, signed out or written to on its behalf, and what can't be taken back is done
 * only for the account the person asked it of. Signing out forgets the session here first, so this computer is
 * signed out at once whether or not the cloud can be reached, and then ends it there.
 *
 * All of it is behind a feature flag, off until accounts ship (`accounts` in the runtime's config, switched by the host
 * as it runs). Off, nothing here reaches the cloud or touches what is kept: nobody reads as signed in, a sign-in doesn't
 * start, each call about the account is refused as signed out, and the session, the device key and a sign-in that
 * ended stay as they were, so turning it on again finds them, reads who is signed in, and goes on.
 */

/** Where the account is, unless the host says otherwise. */
export const CLOUD_ORIGIN = 'https://althar.ai'
const DEVICE_KEY = 'cloud-device-key'
const SESSION = 'cloud-session'
/** Signed out without choosing to: why, and who it was. */
const ENDED = 'cloud-ended'
/** The grant a poll asks by, as RFC 8628 names it. */
const DEVICE_CODE_GRANT = 'urn:ietf:params:oauth:grant-type:device_code'
/** What the device signs to poll, after the cloud's domain for it, so the secret alone gives nothing (`poll_signing_input`). */
const pollInput = (deviceCode: string) => `althar.cloud.device.v1\n${deviceCode}`
/** What the device signs to renew a session, the same way. */
const refreshInput = (refreshToken: string) => `althar.cloud.refresh.v1\n${refreshToken}`
/** How much longer a poll waits each time the cloud says it came too soon. */
const SLOWER = Duration.seconds(5)
/** An access token that ends within this is renewed before it is used. */
const EARLY = 60_000
/** How often who is signed in is read again while signed in. */
export const CLOUD_REFRESH = Duration.minutes(15)

const Started = Schema.Struct({
  deviceCode: Schema.String,
  userCode: Schema.String,
  verificationUri: Schema.String,
  verificationUriComplete: Schema.String,
  expiresIn: Schema.Number,
  interval: Schema.Number,
})
const Tokens = Schema.Struct({
  accessToken: Schema.String,
  refreshToken: Schema.String,
  expiresIn: Schema.Number,
  session: Schema.optional(Schema.String),
})
/** Who is signed in, as the cloud's `/me` says and as it is kept: the cloud's own fields, where it gave them. */
const Me = Schema.Struct({
  /** The account's id: kept from this release on, so a session kept before has none until it is read again. */
  id: Schema.optional(Schema.String),
  name: Schema.String,
  email: Schema.optional(Schema.NullOr(Schema.String)),
  handle: Schema.optional(Schema.NullOr(Schema.String)),
  /** The picture's id at the cloud, which serves it to anyone at `/api/avatars/{id}`. */
  avatar: Schema.optional(Schema.NullOr(Schema.String)),
  deletion: Schema.optional(Schema.NullOr(Schema.Struct({ dueAt: Schema.String }))),
})
type Me = typeof Me.Type
const Refusal = Schema.Struct({ reason: Schema.String })
/** A session as it is kept: its tokens, when the access token ends, its id where the cloud gave one, and who it is. */
const Kept = Schema.Struct({
  accessToken: Schema.String,
  refreshToken: Schema.String,
  expiresAt: Schema.String,
  sessionId: Schema.optional(Schema.String),
  person: Me,
})
type Kept = typeof Kept.Type
const decodeKept = Schema.decodeUnknownOption(Schema.fromJsonString(Kept))
/** A sign-in that ended without the person choosing to, as it is kept. */
const Ended = Schema.Struct({
  why: Schema.Literals(['elsewhere', 'ran_out']),
  person: Me,
  at: Schema.String,
  aside: Schema.Boolean,
})
type Ended = typeof Ended.Type
const decodeEnded = Schema.decodeUnknownOption(Schema.fromJsonString(Ended))

const Methods = Schema.Struct({
  email: Schema.NullOr(Schema.String),
  passkeys: Schema.Array(
    Schema.Struct({
      credentialId: Schema.String,
      name: Schema.String,
      createdAt: Schema.String,
      lastUsedAt: Schema.optional(Schema.NullOr(Schema.String)),
    }),
  ),
  providers: Schema.Array(Schema.Struct({ provider: Schema.String, linkedAt: Schema.String })),
})
const Places = Schema.Array(
  Schema.Struct({
    id: Schema.String,
    via: Schema.String,
    device: Schema.optional(Schema.NullOr(Schema.String)),
    method: Schema.String,
    signedInAt: Schema.String,
    lastSeenAt: Schema.String,
    current: Schema.Boolean,
  }),
)
const Avatar = Schema.Struct({ avatar: Schema.String })
const ConfirmOptions = Schema.Struct({ url: Schema.String })
const Deletion = Schema.Struct({ dueAt: Schema.String })

/** Why a sign-in stopped, in a line for the window. */
const UNREACHABLE = 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.'
const UNKEPT = 'Althar couldn’t keep this sign-in securely. Try again.'
const LEFT = 'This sign-in was left.'
const OFF = 'Althar accounts aren’t available yet.'
const TAKEN = 'This computer was signed in to another Althar account before. Sign in again, and it signs in as new.'
const REVOKED = 'This computer was removed from your account. Sign in again, and it signs in as new.'

/** Why the cloud didn't do what was asked of the person's account, as the window's `CloudRefused` says it. */
export class CloudRefusal extends Schema.TaggedError<CloudRefusal>()('CloudRefusal', {
  why: Schema.Literals([
    'unreachable',
    'signed_out',
    'name_malformed',
    'handle_malformed',
    'handle_taken',
    'picture_unreadable',
    'picture_too_large',
    'confirm',
    'sign_in_again',
    'sole_owner',
    'gone',
    'another_account',
    'refused',
  ]),
  /** The handle that was taken, as the cloud reads it: trimmed and in lowercase. */
  handle: Schema.optional(Schema.String),
}) {}
type Why = CloudRefusal['why']

/** The cloud's reasons for refusing a change to the account, as the window says them. */
const REFUSED: Readonly<Record<string, Why>> = {
  malformed_name: 'name_malformed',
  malformed_handle: 'handle_malformed',
  handle_taken: 'handle_taken',
  not_an_image: 'picture_unreadable',
  image_too_large: 'picture_too_large',
  status_413: 'picture_too_large',
  confirm_it_is_you: 'confirm',
  sign_in_again: 'sign_in_again',
  // With no passkey to confirm by, a sign-in from the last ten minutes is the proof.
  add_a_passkey: 'sign_in_again',
  sole_owner: 'sole_owner',
  not_found: 'gone',
}
/** A renewal the cloud refused because the session ended elsewhere, and because it ran out. */
const ENDED_ELSEWHERE = new Set(['session_ended', 'token_reused', 'unknown_token'])
const RAN_OUT = new Set(['token_expired', 'bad_signature'])

interface Flow {
  state: CloudSignInState
  fiber?: Fiber.Fiber<void>
}

/** A session as a call holds it: as kept, and which one it is (`era`), each sign-in keeping a new one. */
interface Held {
  readonly session: Kept
  readonly era: number
}

/** The same account, as far as is known: a session kept before ids were has none, and is taken for another. */
const samePerson = (a: Me, b: Me) => a.id !== undefined && a.id === b.id

/**
 * What the cloud answered: its body when it took the call; the reason when it refused one (`status_…` where it gave
 * none), with its status; or nothing when it couldn't be reached.
 */
type Answer =
  | { readonly ok: true; readonly body: unknown }
  | { readonly ok: false; readonly reason: string | null; readonly status: number | null }

/**
 * What the cloud answered a call made on this computer's session (`authorized`): its body; or why not, as the cloud
 * said it (`status_…` where it gave no reason), `signed_out` where nobody is signed in or the session ended, and null
 * where the cloud couldn't be reached; with the HTTP status it answered with, where it answered, so a caller tells a
 * cloud that failed (5xx) or asked it to slow down (429) from one that refused, whatever reason it gave.
 */
export type CloudAnswer =
  | { readonly ok: true; readonly body: unknown }
  | { readonly ok: false; readonly reason: string | null; readonly status?: number | null | undefined }

/** A call to the cloud: its method (POST unless said), a JSON body or raw bytes, and the session's token. */
interface Ask {
  readonly method?: string
  readonly body?: unknown
  readonly bytes?: Uint8Array
  readonly token?: string
}

const signature = (key: KeyObject, message: string) => sign(null, Buffer.from(message), key).toString('base64url')
const parsed = (text: string): unknown => {
  if (text === '') return null
  try {
    return JSON.parse(text)
  } catch {
    return null
  }
}
const refused = (why: Why, handle?: string) => Effect.fail(new CloudRefusal({ why, ...(handle === undefined ? {} : { handle }) }))
const isProvider = (provider: string): provider is CloudProvider => (CLOUD_PROVIDERS as ReadonlyArray<string>).includes(provider)
const METHODS = new Set<string>(['passkey', 'email_code', ...CLOUD_PROVIDERS])

export class CloudAccount extends Context.Service<
  CloudAccount,
  {
    /** Who is signed in, as kept: no call to the cloud. Signed out without choosing to, why. */
    readonly account: Effect.Effect<CloudAccountWire>
    readonly start: Effect.Effect<{ readonly flowId: string; readonly state: CloudSignInState }>
    get(flowId: string): Effect.Effect<CloudSignInState>
    cancel(flowId: string): Effect.Effect<void>
    /** Ends the session with the cloud where it can be reached, and forgets it here whether or not. */
    readonly signOut: Effect.Effect<void>
    /** Puts the window's line about a sign-in that ended aside. */
    readonly putEndingAside: Effect.Effect<void>
    changeProfile(change: { readonly name?: string; readonly handle?: string }): Effect.Effect<CloudPerson, CloudRefusal>
    setPicture(bytes: Uint8Array): Effect.Effect<CloudPerson, CloudRefusal>
    readonly removePicture: Effect.Effect<CloudPerson, CloudRefusal>
    readonly ways: Effect.Effect<CloudSignInWays, CloudRefusal>
    removePasskey(passkeyId: string, account?: string): Effect.Effect<void, CloudRefusal>
    unlinkProvider(provider: CloudProvider, account?: string): Effect.Effect<void, CloudRefusal>
    readonly places: Effect.Effect<ReadonlyArray<CloudPlace>, CloudRefusal>
    endPlace(placeId: string): Effect.Effect<void, CloudRefusal>
    /** Opens the page where the person proves it is them with a passkey: the page. */
    readonly confirm: Effect.Effect<{ readonly page: string }, CloudRefusal>
    /** `account`, the account the person asked it of: refused (`another_account`) where another is signed in now. */
    scheduleDeletion(account?: string): Effect.Effect<{ readonly dueAt: string }, CloudRefusal>
    readonly cancelDeletion: Effect.Effect<void, CloudRefusal>
    /**
     * For the rest of the runtime, as the relay's keys and passes: a call to the cloud's API (`/api` before `path`) on
     * this computer's session, its token renewed as these calls' are. A session that ended meanwhile signs this
     * computer out, says why, and is told on the feed (`CloudAccount`), as here.
     */
    authorized(path: string, init?: { readonly method?: string; readonly body?: unknown }): Effect.Effect<CloudAnswer>
    /**
     * For the rest of the runtime, as the relay: once each time the account changed (signed in, signed out, ended
     * elsewhere, or who it is changed), as the window is told. Nothing of the account in it: read it again.
     */
    readonly changes: Stream.Stream<void>
    /**
     * For the rest of the runtime, as the relay: which session is kept here, as a number that moves each time a sign-in
     * keeps one, or it is forgotten. Its tokens' renewal, or an edit to who it is, leaves it: so a change on `changes`
     * with the same person and another number is a new sign-in.
     */
    readonly session: Effect.Effect<number>
    /** Whether accounts are on: a feature flag, off until they ship. Off, nothing here reaches the cloud. */
    readonly on: Effect.Effect<boolean>
    /**
     * Turns accounts on or off, as the host's flag says, and tells the window and the relay as a change of the account.
     * Off, a sign-in under way stops, and what is kept stays; on, who is signed in is read again at once.
     */
    turn(on: boolean): Effect.Effect<void>
  }
>()('@althar/runtime/CloudAccount') {
  static readonly layer: Layer.Layer<CloudAccount, never, RuntimeConfig | Secrets | Live> = Layer.effect(
    CloudAccount,
    Effect.gen(function* () {
      const config = yield* RuntimeConfig
      const secrets = yield* Secrets
      const live = yield* Live
      const background = yield* Background
      const scope = yield* Scope.Scope
      const origin = (config.cloudOrigin ?? CLOUD_ORIGIN).replace(/\/+$/, '')
      const fetch: Fetch = config.fetch ?? globalThis.fetch
      const flows = new Map<string, Flow>()
      // The session is renewed one at a time, across the cloud's answer: a refresh token used twice ends the session.
      const renewing = Semaphore.makeUnsafe(1)
      // What is kept is read and written one at a time, never across a call to the cloud, so signing out never waits on one.
      const lock = Semaphore.makeUnsafe(1)
      // Which session is kept: one more each time a sign-in keeps one, or it is forgotten. Read and moved inside the lock.
      let era = 0
      // How often who is signed in was written: a read of them begun before a write is older than it, and isn't kept.
      let changes = 0
      /** The person's picture, by its id at the cloud, as a `data:` URL: the current one only. */
      const pictures = new Map<string, string>()
      let made = 0
      // Whether accounts are on (the feature flag): read before anything reaches the cloud or what is kept.
      let on = config.accounts === true
      /** `effect` while accounts are on; `otherwise` while they're off, which reaches nothing. */
      const whileOn = <A, E>(effect: Effect.Effect<A, E>, otherwise: Effect.Effect<A, E>) => Effect.suspend(() => (on ? effect : otherwise))
      // A sign-in still under way when the runtime stops stops with it: its fiber is the layer's scope's, so it ends with it.
      yield* Effect.addFinalizer(() => Effect.sync(() => flows.clear()))

      /** The window hears the account changed, and reads it again: nothing of it goes on the feed, which every client hears. */
      const changed = listeners<void>()
      const told = Effect.andThen(live.publish({ _tag: 'CloudAccount' }), changed.tell(undefined))

      /** Whether accounts are on now, read at the moment something would reach the cloud or what is kept. */
      const isOn = () => on
      /** What a call answers that never went, as accounts are off: as if the cloud couldn't be reached, so nothing is kept of it. */
      const NOT_ASKED: Answer = { ok: false, reason: null, status: null }

      /**
       * A call to the cloud's API, with JSON both ways: none while accounts are off, checked as it would go, so work begun
       * before they were turned off reaches nothing after.
       */
      const ask = (path: string, init: Ask) => Effect.suspend(() => (isOn() ? asked(path, init) : Effect.succeed(NOT_ASKED)))
      const asked = (path: string, init: Ask) =>
        Effect.tryPromise(async (): Promise<Answer> => {
          const response = await fetch(`${origin}/api${path}`, {
            method: init.method ?? 'POST',
            headers: {
              accept: 'application/json',
              ...(init.body === undefined ? {} : { 'content-type': 'application/json' }),
              ...(init.bytes === undefined ? {} : { 'content-type': 'application/octet-stream' }),
              ...(init.token === undefined ? {} : { authorization: `Bearer ${init.token}` }),
            },
            ...(init.body === undefined ? {} : { body: JSON.stringify(init.body) }),
            ...(init.bytes === undefined ? {} : { body: init.bytes }),
          })
          const body = parsed(await response.text())
          if (response.ok) return { ok: true, body }
          const refusal = Schema.decodeUnknownOption(Refusal)(body)
          return {
            ok: false,
            reason: refusal._tag === 'Some' ? refusal.value.reason : `status_${response.status}`,
            status: response.status,
          }
        }).pipe(Effect.orElseSucceed((): Answer => ({ ok: false, reason: null, status: null })))

      /** This computer's device key: made once, its private half kept as a secret. */
      const keptKey = secrets.get(DEVICE_KEY).pipe(
        Effect.flatMap((kept) =>
          kept === null
            ? Effect.succeed(null)
            : Effect.try(() => createPrivateKey({ key: Buffer.from(kept, 'base64url'), format: 'der', type: 'pkcs8' })),
        ),
        Effect.orElseSucceed(() => null),
      )
      const deviceKey = Effect.gen(function* () {
        const read = yield* keptKey
        if (read !== null) return read
        // None yet, or one that can't be read: a new one, which the cloud meets as a new device.
        const { privateKey } = generateKeyPairSync('ed25519')
        yield* secrets.set(DEVICE_KEY, privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64url'))
        return privateKey
      })
      const publicKeyOf = (key: KeyObject): string => {
        const jwk = key.export({ format: 'jwk' })
        return typeof jwk.x === 'string' ? jwk.x : ''
      }

      const kept = secrets.get(SESSION).pipe(
        Effect.map((text) => (text === null ? null : decodeKept(text))),
        Effect.map((found) => (found === null || found._tag === 'None' ? null : found.value)),
        Effect.orElseSucceed(() => null),
      )
      const keptEnded = secrets.get(ENDED).pipe(
        Effect.map((text) => (text === null ? null : decodeEnded(text))),
        Effect.map((found) => (found === null || found._tag === 'None' ? null : found.value)),
        Effect.orElseSucceed(() => null),
      )
      const keep = (session: Kept) => secrets.set(SESSION, JSON.stringify(session satisfies Kept))

      const personOf = (me: Me): CloudPerson => {
        const picture = me.avatar == null ? undefined : pictures.get(me.avatar)
        return {
          ...(me.id === undefined ? {} : { id: me.id }),
          name: me.name,
          email: me.email ?? '',
          ...(me.handle == null ? {} : { handle: me.handle }),
          ...(picture === undefined ? {} : { picture }),
          ...(me.deletion == null ? {} : { deletion: { dueAt: me.deletion.dueAt } }),
        }
      }

      /** The picture behind an id, fetched once: the cloud serves it to anyone, as it is the person's public face. True where it is new. */
      const fetchPicture = (avatar: string | null | undefined) =>
        avatar == null || pictures.has(avatar) || !isOn()
          ? Effect.succeed(false)
          : Effect.tryPromise(async () => {
              const response = await fetch(`${origin}/api/avatars/${encodeURIComponent(avatar)}`)
              const type = response.headers.get('content-type')?.split(';')[0]?.trim() ?? ''
              if (!response.ok || !type.startsWith('image/')) return false
              const bytes = Buffer.from(await response.arrayBuffer())
              pictures.clear()
              pictures.set(avatar, `data:${type};base64,${bytes.toString('base64')}`)
              return true
            }).pipe(Effect.orElseSucceed(() => false))

      /**
       * Signed out without choosing to: the session and the device key forgotten (the cloud may have removed this
       * computer, whose key then signs in nothing), who it was kept, and the window told. Inside the lock. Not while
       * accounts are off: what is kept stays as it was, and turning them on finds out again.
       */
      const endHere = (why: Ended['why'], person: Me) =>
        Effect.gen(function* () {
          if (!isOn()) return
          const at = new Date(yield* Clock.currentTimeMillis).toISOString()
          era += 1
          changes += 1
          yield* secrets.set(ENDED, JSON.stringify({ why, person, at, aside: false } satisfies Ended))
          yield* secrets.remove(SESSION)
          yield* secrets.remove(DEVICE_KEY)
        }).pipe(Effect.ignore, Effect.andThen(Effect.suspend(() => (isOn() ? told : Effect.void))))

      /** Asks the cloud for a new pair of tokens for a session, by its refresh token signed with the device key. */
      const renew = (session: Kept, key: KeyObject) =>
        ask('/token', {
          body: {
            grantType: 'refresh_token',
            refreshToken: session.refreshToken,
            signature: signature(key, refreshInput(session.refreshToken)),
          },
        })

      /** Why a renewal the cloud refused ended the session: elsewhere, or ran out; null where it may yet be renewed. */
      const endedBy = (reason: string | null): Ended['why'] | null =>
        reason === null ? null : ENDED_ELSEWHERE.has(reason) ? 'elsewhere' : RAN_OUT.has(reason) ? 'ran_out' : null

      /** The session kept now, for a call whose own session went while it was renewed: the same account's, or none. */
      const keptSince = (was: Kept) =>
        lock.withPermits(1)(
          Effect.gen(function* () {
            const session = yield* kept
            if (session === null) return yield* refused('signed_out')
            if (!samePerson(was.person, session.person)) return yield* refused('another_account')
            return { session, era }
          }),
        )

      /**
       * The session as kept, its access token good for a minute more: renewed where it isn't, or where the cloud turned
       * down the token kept now (`force`). Renewed, the new refresh token is kept in place of the one used. Held for a
       * call (`on`), it is that call's session: where a sign-in has since kept another, the call goes on, on it, only
       * for the same account, and otherwise nothing is renewed or ended on its behalf. What the cloud answers a renewal
       * is kept, or ends the session, only where that session is still the one kept: signed out, or signed in again,
       * while the cloud answered, it is dropped.
       */
      const fresh = (force: boolean, on?: Held): Effect.Effect<Held, CloudRefusal> =>
        // On a fiber of the account's own, holding the renewal's turn until it settles: whoever asked may stop waiting (the
        // relay closing its attempt as accounts go off, say), but a renewal already sent is kept, as the cloud has taken
        // the refresh token it used, which works only once.
        Effect.flatMap(background.fork('CloudAccount.fresh', freshHere(force, on), scope), Fiber.join)
      const freshHere = (force: boolean, on?: Held): Effect.Effect<Held, CloudRefusal> =>
        renewing.withPermits(1)(
          Effect.gen(function* () {
            const { session, current } = yield* lock.withPermits(1)(Effect.map(kept, (found) => ({ session: found, current: era })))
            if (session === null) return yield* refused('signed_out')
            const replaced = on !== undefined && on.era !== current
            if (replaced && !samePerson(on.session.person, session.person)) return yield* refused('another_account')
            const now = yield* Clock.currentTimeMillis
            // Renewed where the cloud turned down the token kept now: not where another call turned down with it renewed it
            // already, or where a sign-in kept a new session since.
            const turnedDown = force && (on === undefined || (!replaced && on.session.accessToken === session.accessToken))
            if (!turnedDown && Date.parse(session.expiresAt) - now > EARLY) return { session, era: current }
            const key = yield* keptKey
            if (key === null) {
              yield* lock.withPermits(1)(Effect.suspend(() => (era === current ? endHere('ran_out', session.person) : Effect.void)))
              return yield* refused('signed_out')
            }
            const answer = yield* renew(session, key)
            const tokens = answer.ok ? Schema.decodeUnknownOption(Tokens)(answer.body) : null
            const renewed: Kept | null =
              tokens === null || tokens._tag === 'None'
                ? null
                : {
                    ...session,
                    accessToken: tokens.value.accessToken,
                    refreshToken: tokens.value.refreshToken,
                    expiresAt: new Date(now + tokens.value.expiresIn * 1000).toISOString(),
                    ...(tokens.value.session === undefined ? {} : { sessionId: tokens.value.session }),
                  }
            const why = answer.ok ? null : endedBy(answer.reason)
            const outcome = yield* lock.withPermits(1)(
              Effect.gen(function* () {
                if (era !== current) return 'moved' as const
                if (why !== null) {
                  yield* endHere(why, session.person)
                  return 'ended' as const
                }
                if (renewed === null) return 'unreachable' as const
                // Kept even where accounts were turned off as the cloud answered: it took the old refresh token, which works
                // once, so this is the session from now on, for when they are on again.
                yield* keep(renewed).pipe(Effect.catch(() => refused('refused')))
                return renewed
              }),
            )
            if (outcome === 'ended') return yield* refused('signed_out')
            if (outcome === 'unreachable') return yield* refused('unreachable')
            if (outcome !== 'moved') return { session: outcome, era: current }
            // Signed out while it was renewed: the session the cloud just renewed is ended there too, with its new token.
            return yield* keptSince(session).pipe(
              Effect.tapError((refusal) =>
                refusal.why === 'signed_out' && renewed !== null
                  ? background.fork('CloudAccount.signOut', ask('/sign-out', { token: renewed.accessToken }), scope)
                  : Effect.void,
              ),
            )
          }),
        )

      /**
       * A call on the session (`at`, where the caller holds one already), as the cloud answered it, and the session it
       * answered on. Turned down, the token is renewed and it is asked again; a session that ended meanwhile signs this
       * computer out, where it is still the one kept. Fails only where nobody is signed in any more (`signed_out`), another
       * account is (`another_account`), or the session couldn't be renewed.
       */
      const onSession = (path: string, init: Ask, at?: Held): Effect.Effect<{ answer: Answer; held: Held }, CloudRefusal> =>
        Effect.gen(function* () {
          let held = yield* fresh(false, at)
          let answer = yield* ask(path, { ...init, token: held.session.accessToken })
          // Turned down: the session may have ended meanwhile, which renewing it says.
          if (!answer.ok && answer.status === 401) {
            held = yield* fresh(true, held)
            answer = yield* ask(path, { ...init, token: held.session.accessToken })
          }
          if (!answer.ok && (answer.status === 401 || answer.reason === 'session_ended')) {
            const ended = held
            yield* lock.withPermits(1)(
              Effect.gen(function* () {
                const session = yield* kept
                if (session !== null && era === ended.era) yield* endHere('elsewhere', session.person)
              }),
            )
            return yield* refused('signed_out')
          }
          return { answer, held }
        })

      /**
       * A call about the person's account, on the session: what the cloud answered and the session it answered on, or why
       * it refused, as the window says it (`also` for what a call's refusals mean besides).
       */
      const authed = (path: string, init: Ask, also: Readonly<Record<string, Why>> = {}, at?: Held) =>
        Effect.flatMap(onSession(path, init, at), ({ answer, held }) => {
          if (answer.ok) return Effect.succeed({ body: answer.body, held })
          if (answer.status === null || answer.status >= 500) return refused('unreachable')
          return refused((answer.reason === null ? undefined : (also[answer.reason] ?? REFUSED[answer.reason])) ?? 'refused')
        })

      /** The session kept now, for a change that can't be taken back: none, where it isn't the account it was asked of. */
      const holding = (account: string | undefined) =>
        Effect.gen(function* () {
          const held = yield* fresh(false)
          if (account !== undefined && held.session.person.id !== account) return yield* refused('another_account')
          return held
        })

      const decoded = <S extends Schema.Top & { readonly DecodingServices: never }>(schema: S, body: unknown) =>
        Effect.fromOption(Schema.decodeUnknownOption(schema)(body)).pipe(Effect.catch(() => refused('unreachable')))

      /**
       * Who is signed in, changed as the cloud now says on the session it answered on (`on`), and kept: who is kept now.
       * Another session kept since, or, for a read begun at `since`, a change written since, and what is kept stays.
       */
      const keepPerson = (on: Held, change: (was: Me) => Me, since?: number) =>
        lock.withPermits(1)(
          Effect.gen(function* () {
            const session = yield* kept
            if (session === null) return yield* refused('signed_out')
            // Accounts turned off while the cloud answered: what it said isn't kept.
            if (!isOn()) return session.person
            if (on.era !== era || (since !== undefined && since !== changes)) return session.person
            const person = change(session.person)
            yield* keep({ ...session, person }).pipe(Effect.catch(() => refused('refused')))
            changes += 1
            return person
          }),
        )

      /** Who is signed in, read again from the cloud, with their picture: the window told where anything changed. */
      const readMe = Effect.gen(function* () {
        const since = changes
        const { body, held } = yield* authed('/me', { method: 'GET' })
        const me = yield* decoded(Me, body)
        const person = yield* keepPerson(held, () => me, since)
        const newPicture = yield* fetchPicture(person.avatar)
        if (newPicture || JSON.stringify(held.session.person) !== JSON.stringify(person)) yield* told
      })

      /** Who is signed in, read again where anyone is: nothing while accounts are off. */
      const refresh = Effect.gen(function* () {
        if (on && (yield* kept) !== null) yield* readMe
      }).pipe(Effect.ignore)

      // While signed in, as the runtime starts and every quarter of an hour: who they are, and whether they still are.
      yield* background.every('CloudAccount.refresh', CLOUD_REFRESH, refresh, { first: 'now', scope })

      /** Signs in by a code: asks for it, shows it, opens its page, then polls until the browser confirms it or it ends. */
      const signIn = (flow: Flow) =>
        Effect.gen(function* () {
          const key = yield* deviceKey
          const begun = yield* ask('/device/code', {
            body: { client: 'desktop', device: { publicKey: publicKeyOf(key), name: config.deviceName } },
          })
          const started = begun.ok ? Schema.decodeUnknownOption(Started)(begun.body) : null
          if (started === null || started._tag === 'None') {
            flow.state = { state: 'failed', message: UNREACHABLE }
            return
          }
          const grant = started.value
          const now = yield* Clock.currentTimeMillis
          const ends = now + grant.expiresIn * 1000
          flow.state = {
            state: 'code',
            code: grant.userCode,
            page: grant.verificationUri,
            link: grant.verificationUriComplete,
            expiresAt: new Date(ends).toISOString(),
          }
          if (config.openUrl) yield* config.openUrl(grant.verificationUriComplete)
          let wait = Duration.seconds(Math.max(1, grant.interval))
          while (true) {
            yield* Effect.sleep(wait)
            if ((yield* Clock.currentTimeMillis) >= ends) {
              flow.state = { state: 'expired' }
              return
            }
            const polled = yield* ask('/token', {
              body: { grantType: DEVICE_CODE_GRANT, deviceCode: grant.deviceCode, signature: signature(key, pollInput(grant.deviceCode)) },
            })
            if (!polled.ok) {
              // Unreached, or not yet: it asks again. Too soon: it waits longer. Anything else ends it.
              if (polled.reason === null || polled.reason === 'authorization_pending') continue
              if (polled.reason === 'slow_down') {
                wait = Duration.sum(wait, SLOWER)
                continue
              }
              // The key is another person's, or this computer was removed: the next sign-in makes a new one.
              if (polled.reason === 'device_taken' || polled.reason === 'device_revoked') yield* secrets.remove(DEVICE_KEY)
              flow.state =
                polled.reason === 'access_denied'
                  ? { state: 'stopped' }
                  : polled.reason === 'expired_token'
                    ? { state: 'expired' }
                    : polled.reason === 'device_taken'
                      ? { state: 'failed', message: TAKEN }
                      : polled.reason === 'device_revoked'
                        ? { state: 'failed', message: REVOKED }
                        : { state: 'failed', message: UNREACHABLE }
              return
            }
            const tokens = Schema.decodeUnknownOption(Tokens)(polled.body)
            if (tokens._tag === 'None') {
              flow.state = { state: 'failed', message: UNREACHABLE }
              return
            }
            const asked = yield* ask('/me', { method: 'GET', token: tokens.value.accessToken })
            const me = asked.ok ? Schema.decodeUnknownOption(Me)(asked.body) : null
            if (me === null || me._tag === 'None') {
              flow.state = { state: 'failed', message: UNREACHABLE }
              return
            }
            // Accounts turned off as the browser confirmed it: nothing is kept, and what was kept before stays.
            if (!isOn()) {
              flow.state = { state: 'failed', message: OFF }
              return
            }
            const signedAt = yield* Clock.currentTimeMillis
            // Signed in again over a session still kept (to prove it is them, say): the new one takes its place.
            const before = yield* lock.withPermits(1)(
              Effect.gen(function* () {
                const was = yield* kept
                era += 1
                changes += 1
                yield* keep({
                  accessToken: tokens.value.accessToken,
                  refreshToken: tokens.value.refreshToken,
                  expiresAt: new Date(signedAt + tokens.value.expiresIn * 1000).toISOString(),
                  ...(tokens.value.session === undefined ? {} : { sessionId: tokens.value.session }),
                  person: me.value,
                })
                yield* secrets.remove(ENDED)
                return was
              }),
            )
            if (before !== null && before.refreshToken !== tokens.value.refreshToken)
              yield* before.sessionId === undefined
                ? ask('/sign-out', { token: before.accessToken })
                : ask(`/me/sessions/${encodeURIComponent(before.sessionId)}`, { method: 'DELETE', token: tokens.value.accessToken })
            yield* fetchPicture(me.value.avatar)
            flow.state = { state: 'done', person: personOf(me.value) }
            yield* told
            return
          }
        }).pipe(
          Effect.catch(() =>
            Effect.sync(() => {
              flow.state = { state: 'failed', message: UNKEPT }
            }),
          ),
        )

      const stop = (flowId: string) =>
        Effect.suspend(() => {
          const flow = flows.get(flowId)
          flows.delete(flowId)
          return flow?.fiber === undefined ? Effect.void : Fiber.interrupt(flow.fiber)
        })

      /**
       * Ends a session this computer has forgotten at the cloud, where it can be reached: renewed first where its token
       * ended, after any renewal under way, whose refresh token would otherwise be used twice.
       */
      const endAtCloud = (session: Kept) =>
        Effect.gen(function* () {
          let token = session.accessToken
          if (Date.parse(session.expiresAt) - (yield* Clock.currentTimeMillis) <= EARLY) {
            const key = yield* keptKey
            const answer = key === null ? null : yield* renewing.withPermits(1)(renew(session, key))
            const tokens = answer?.ok === true ? Schema.decodeUnknownOption(Tokens)(answer.body) : null
            // Ended there already, by a renewal under way as it was forgotten, or unreached: forgotten here is what was asked.
            if (tokens === null || tokens._tag === 'None') return
            token = tokens.value.accessToken
          }
          yield* ask('/sign-out', { token })
        })

      const signOut = Effect.gen(function* () {
        // Forgotten here first, so this computer is signed out at once, reached or not; then ended at the cloud behind it.
        const was = yield* lock.withPermits(1)(
          Effect.gen(function* () {
            const session = yield* kept
            era += 1
            changes += 1
            yield* Effect.all([secrets.remove(SESSION), secrets.remove(ENDED)]).pipe(Effect.ignore)
            return session
          }),
        )
        yield* told
        if (was !== null) yield* background.fork('CloudAccount.signOut', endAtCloud(was), scope)
      })

      const real = {
        changes: Stream.unwrap(Effect.map(changed.listen, Stream.fromQueue)),
        session: Effect.sync(() => era),
        authorized: (path, init = {}) =>
          onSession(path, {
            ...(init.method === undefined ? {} : { method: init.method }),
            ...(init.body === undefined ? {} : { body: init.body }),
          }).pipe(
            Effect.map(({ answer }): CloudAnswer =>
              answer.ok ? answer : { ok: false, reason: answer.status === null ? null : answer.reason, status: answer.status },
            ),
            // Signed out, or signed in to another account since it was asked: the session it was asked on ended.
            Effect.catch((refusal) =>
              Effect.succeed<CloudAnswer>({
                ok: false,
                reason: refusal.why === 'signed_out' || refusal.why === 'another_account' ? 'signed_out' : null,
              }),
            ),
          ),
        account: Effect.gen(function* () {
          const session = yield* kept
          const ended = session === null ? yield* keptEnded : null
          return {
            person: session === null ? null : personOf(session.person),
            ...(ended === null ? {} : { ended: { why: ended.why, person: personOf(ended.person), at: ended.at, aside: ended.aside } }),
          }
        }),
        start: Effect.gen(function* () {
          yield* Effect.forEach([...flows.keys()], stop, { discard: true })
          const clock = yield* Clock.Clock
          const flowId = `cloud_${clock.currentTimeMillisUnsafe().toString(36)}_${(made += 1)}`
          const flow: Flow = { state: { state: 'starting' } }
          flows.set(flowId, flow)
          flow.fiber = yield* background.fork('CloudAccount.signIn', signIn(flow), scope)
          return { flowId, state: flow.state }
        }),
        get: (flowId) => Effect.sync(() => flows.get(flowId)?.state ?? { state: 'failed', message: LEFT }),
        cancel: stop,
        signOut,
        putEndingAside: lock
          .withPermits(1)(
            Effect.gen(function* () {
              const ended = yield* keptEnded
              if (ended !== null && !ended.aside) yield* secrets.set(ENDED, JSON.stringify({ ...ended, aside: true } satisfies Ended))
            }),
          )
          .pipe(Effect.ignore, Effect.andThen(told)),
        changeProfile: (change) =>
          Effect.gen(function* () {
            const { body, held } = yield* authed('/me', {
              method: 'PATCH',
              body: {
                ...(change.name === undefined ? {} : { name: change.name }),
                ...(change.handle === undefined ? {} : { handle: change.handle }),
              },
            }).pipe(
              Effect.mapError((refusal) =>
                refusal.why === 'handle_taken' && change.handle !== undefined
                  ? new CloudRefusal({ why: 'handle_taken', handle: change.handle.trim().toLowerCase() })
                  : refusal,
              ),
            )
            const me = yield* decoded(Me, body)
            // The cloud's answer is the profile alone: a deletion asked for stays as kept.
            const person = yield* keepPerson(held, (was) => ({ ...me, deletion: was.deletion ?? null }))
            yield* told
            return personOf(person)
          }),
        setPicture: (bytes) =>
          Effect.gen(function* () {
            const { body, held } = yield* authed('/me/avatar', { method: 'PUT', bytes }, { status_422: 'picture_unreadable' })
            const { avatar } = yield* decoded(Avatar, body)
            yield* fetchPicture(avatar)
            const person = yield* keepPerson(held, (was) => ({ ...was, avatar }))
            yield* told
            return personOf(person)
          }),
        removePicture: Effect.gen(function* () {
          const { held } = yield* authed('/me/avatar', { method: 'DELETE' })
          const person = yield* keepPerson(held, (was) => ({ ...was, avatar: null }))
          yield* told
          return personOf(person)
        }),
        ways: Effect.gen(function* () {
          const methods = yield* decoded(Methods, (yield* authed('/me/sign-in-methods', { method: 'GET' })).body)
          return {
            email: methods.email,
            passkeys: methods.passkeys.map((passkey) => ({
              id: passkey.credentialId,
              name: passkey.name,
              addedAt: passkey.createdAt,
              ...(passkey.lastUsedAt == null ? {} : { lastUsedAt: passkey.lastUsedAt }),
            })),
            // An account elsewhere this release has no name for isn't listed: it can't be unlinked from here.
            providers: methods.providers.flatMap(({ provider, linkedAt }) => (isProvider(provider) ? [{ provider, linkedAt }] : [])),
            addPasskey: `${origin}/passkeys/new`,
          }
        }),
        removePasskey: (passkeyId, account) =>
          Effect.flatMap(holding(account), (held) =>
            authed(`/me/passkeys/${encodeURIComponent(passkeyId)}`, { method: 'DELETE' }, {}, held),
          ).pipe(Effect.asVoid),
        unlinkProvider: (provider, account) =>
          Effect.flatMap(holding(account), (held) => authed(`/me/providers/${provider}`, { method: 'DELETE' }, {}, held)).pipe(
            Effect.asVoid,
          ),
        places: Effect.gen(function* () {
          const places = yield* decoded(Places, (yield* authed('/me/sessions', { method: 'GET' })).body)
          return places.map((place): CloudPlace => {
            const via = place.via === 'app' || place.via === 'browser' ? place.via : place.device == null ? 'browser' : 'app'
            return {
              id: place.id,
              via,
              ...(place.device == null ? {} : { device: place.device }),
              ...(METHODS.has(place.method) ? { method: place.method as NonNullable<CloudPlace['method']> } : {}),
              signedInAt: place.signedInAt,
              lastSeenAt: place.lastSeenAt,
              here: place.current,
            }
          })
        }),
        endPlace: (placeId) =>
          Effect.gen(function* () {
            const session = yield* kept
            if (session?.sessionId === placeId) return yield* signOut
            // One already ended is as asked.
            yield* authed(`/me/sessions/${encodeURIComponent(placeId)}`, { method: 'DELETE' }).pipe(
              Effect.catchIf(
                (refusal) => refusal.why === 'gone',
                () => Effect.void,
              ),
            )
          }),
        confirm: Effect.gen(function* () {
          const { url } = yield* decoded(ConfirmOptions, (yield* authed('/me/confirm/options', {})).body)
          if (config.openUrl) yield* config.openUrl(url)
          return { page: url }
        }),
        scheduleDeletion: (account) =>
          Effect.gen(function* () {
            const { body, held } = yield* authed('/me/deletion', {}, {}, yield* holding(account))
            const { dueAt } = yield* decoded(Deletion, body)
            yield* keepPerson(held, (was) => ({ ...was, deletion: { dueAt } }))
            yield* told
            return { dueAt }
          }),
        cancelDeletion: Effect.gen(function* () {
          const held = yield* fresh(false)
          // Nothing to cancel any more is as asked.
          const answered = yield* authed('/me/deletion', { method: 'DELETE' }, {}, held).pipe(
            Effect.map(({ held: on }) => on),
            Effect.catchIf(
              (refusal) => refusal.why === 'gone',
              () => Effect.succeed(held),
            ),
          )
          yield* keepPerson(answered, (was) => ({ ...was, deletion: null }))
          yield* told
        }),
      } satisfies Omit<CloudAccount['Service'], 'on' | 'turn'>

      /** Refused as signed out: while accounts are off, nobody is signed in here as far as the window can tell. */
      const signedOut = refused('signed_out')
      return CloudAccount.of({
        changes: real.changes,
        session: real.session,
        on: Effect.sync(() => on),
        turn: (next) =>
          Effect.suspend(() => {
            if (next === on) return Effect.void
            on = next
            // Off, a sign-in under way stops where it is, before it keeps anything.
            const stopped = next ? Effect.void : Effect.forEach([...flows.keys()], stop, { discard: true })
            // On, who is signed in is read again at once, as the runtime starting does, rather than a quarter of an hour on.
            const woken = next ? background.fork('CloudAccount.woken', refresh, scope) : Effect.void
            return Effect.all([stopped, told, woken], { discard: true })
          }),
        authorized: (path, init) => whileOn(real.authorized(path, init), Effect.succeed<CloudAnswer>({ ok: false, reason: 'signed_out' })),
        account: whileOn(real.account, Effect.succeed<CloudAccountWire>({ person: null })),
        start: whileOn(
          real.start,
          Effect.sync(() => ({ flowId: `cloud_off_${(made += 1)}`, state: { state: 'failed', message: OFF } as const })),
        ),
        get: (flowId) => whileOn(real.get(flowId), Effect.succeed<CloudSignInState>({ state: 'failed', message: OFF })),
        cancel: real.cancel,
        // Off, signing out forgets nothing: the session kept from before is there when accounts are on again.
        signOut: whileOn(real.signOut, Effect.void),
        putEndingAside: whileOn(real.putEndingAside, Effect.void),
        changeProfile: (change) => whileOn(real.changeProfile(change), signedOut),
        setPicture: (bytes) => whileOn(real.setPicture(bytes), signedOut),
        removePicture: whileOn(real.removePicture, signedOut),
        ways: whileOn(real.ways, signedOut),
        removePasskey: (passkeyId, account) => whileOn(real.removePasskey(passkeyId, account), signedOut),
        unlinkProvider: (provider, account) => whileOn(real.unlinkProvider(provider, account), signedOut),
        places: whileOn(real.places, signedOut),
        endPlace: (placeId) => whileOn(real.endPlace(placeId), signedOut),
        confirm: whileOn(real.confirm, signedOut),
        scheduleDeletion: (account) => whileOn(real.scheduleDeletion(account), signedOut),
        cancelDeletion: whileOn(real.cancelDeletion, signedOut),
      })
    }),
  )
}
