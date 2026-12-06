import { createPrivateKey, generateKeyPairSync, type KeyObject, sign } from 'node:crypto'

import type { CloudAccount as CloudAccountWire, CloudPerson, CloudSignInState } from '@althar/contracts'
import type { Fetch } from '@althar/connectors'
import { Clock, Context, Duration, Effect, Fiber, Layer, Schema, Scope } from 'effect'

import { Background } from '../kit/background/background'
import { RuntimeConfig } from '../store/instance/config'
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
 */

/** Where the account is, unless the host says otherwise. */
export const CLOUD_ORIGIN = 'https://althar.ai'
const DEVICE_KEY = 'cloud-device-key'
const SESSION = 'cloud-session'
/** The grant a poll asks by, as RFC 8628 names it. */
const DEVICE_CODE_GRANT = 'urn:ietf:params:oauth:grant-type:device_code'
/** What the device signs to poll, after the cloud's domain for it, so the secret alone gives nothing (`poll_signing_input`). */
const pollInput = (deviceCode: string) => `althar.cloud.device.v1\n${deviceCode}`
/** How much longer a poll waits each time the cloud says it came too soon. */
const SLOWER = Duration.seconds(5)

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
})
const Me = Schema.Struct({ name: Schema.String, email: Schema.String, handle: Schema.optional(Schema.String) })
const Refusal = Schema.Struct({ reason: Schema.String })
/** A session as it is kept: its tokens, when the access token ends, and who it is. */
const Kept = Schema.Struct({
  accessToken: Schema.String,
  refreshToken: Schema.String,
  expiresAt: Schema.String,
  person: Me,
})
const decodeKept = Schema.decodeUnknownOption(Schema.fromJsonString(Kept))

/** Why a sign-in stopped, in a line for the window. */
const UNREACHABLE = 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.'
const UNKEPT = 'Althar couldn’t keep this sign-in securely. Try again.'
const LEFT = 'This sign-in was left.'

interface Flow {
  state: CloudSignInState
  fiber?: Fiber.Fiber<void>
}

/** What the cloud answered: its body when it took the call, the reason when it refused one, or nothing when it couldn't be reached. */
type Answer = { readonly ok: true; readonly body: unknown } | { readonly ok: false; readonly reason: string | null }

const signature = (key: KeyObject, message: string) => sign(null, Buffer.from(message), key).toString('base64url')

export class CloudAccount extends Context.Service<
  CloudAccount,
  {
    /** Who is signed in, as kept: no call to the cloud. */
    readonly account: Effect.Effect<CloudAccountWire>
    readonly start: Effect.Effect<{ readonly flowId: string; readonly state: CloudSignInState }>
    get(flowId: string): Effect.Effect<CloudSignInState>
    cancel(flowId: string): Effect.Effect<void>
    /** Ends the session with the cloud where it can be reached, and forgets it here whether or not. */
    readonly signOut: Effect.Effect<void>
  }
>()('@althar/runtime/CloudAccount') {
  static readonly layer: Layer.Layer<CloudAccount, never, RuntimeConfig | Secrets> = Layer.effect(
    CloudAccount,
    Effect.gen(function* () {
      const config = yield* RuntimeConfig
      const secrets = yield* Secrets
      const background = yield* Background
      const scope = yield* Scope.Scope
      const origin = (config.cloudOrigin ?? CLOUD_ORIGIN).replace(/\/+$/, '')
      const fetch: Fetch = config.fetch ?? globalThis.fetch
      const flows = new Map<string, Flow>()
      let made = 0
      // A sign-in still under way when the runtime stops stops with it.
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          for (const flow of flows.values()) if (flow.fiber) Effect.runFork(Fiber.interrupt(flow.fiber))
          flows.clear()
        }),
      )

      /** A call to the cloud's API, with JSON both ways. */
      const ask = (path: string, init: { readonly body?: unknown; readonly token?: string; readonly method?: string }) =>
        Effect.tryPromise(async (): Promise<Answer> => {
          const response = await fetch(`${origin}/api${path}`, {
            method: init.method ?? 'POST',
            headers: {
              accept: 'application/json',
              ...(init.body === undefined ? {} : { 'content-type': 'application/json' }),
              ...(init.token === undefined ? {} : { authorization: `Bearer ${init.token}` }),
            },
            ...(init.body === undefined ? {} : { body: JSON.stringify(init.body) }),
          })
          const text = await response.text()
          const body: unknown = text === '' ? null : JSON.parse(text)
          if (response.ok) return { ok: true, body }
          const refusal = Schema.decodeUnknownOption(Refusal)(body)
          return { ok: false, reason: refusal._tag === 'Some' ? refusal.value.reason : `status_${response.status}` }
        }).pipe(Effect.orElseSucceed((): Answer => ({ ok: false, reason: null })))

      /** This computer's device key: made once, its private half kept as a secret. */
      const deviceKey = Effect.gen(function* () {
        const kept = yield* secrets.get(DEVICE_KEY)
        const read =
          kept === null
            ? null
            : yield* Effect.try(() => createPrivateKey({ key: Buffer.from(kept, 'base64url'), format: 'der', type: 'pkcs8' })).pipe(
                Effect.orElseSucceed(() => null),
              )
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
      const personOf = (me: typeof Me.Type): CloudPerson => ({
        name: me.name,
        email: me.email,
        ...(me.handle === undefined ? {} : { handle: me.handle }),
      })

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
              flow.state =
                polled.reason === 'access_denied'
                  ? { state: 'stopped' }
                  : polled.reason === 'expired_token'
                    ? { state: 'expired' }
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
            const signedAt = yield* Clock.currentTimeMillis
            yield* secrets.set(
              SESSION,
              JSON.stringify({
                accessToken: tokens.value.accessToken,
                refreshToken: tokens.value.refreshToken,
                expiresAt: new Date(signedAt + tokens.value.expiresIn * 1000).toISOString(),
                person: me.value,
              } satisfies typeof Kept.Type),
            )
            flow.state = { state: 'done', person: personOf(me.value) }
            return
          }
        }).pipe(
          Effect.catch(() =>
            Effect.sync(() => {
              flow.state = { state: 'failed', message: UNKEPT }
            }),
          ),
        )

      const stop = (flowId: string) => {
        const flow = flows.get(flowId)
        if (flow === undefined) return
        if (flow.fiber) Effect.runFork(Fiber.interrupt(flow.fiber))
        flows.delete(flowId)
      }

      return CloudAccount.of({
        account: kept.pipe(Effect.map((session) => ({ person: session === null ? null : personOf(session.person) }))),
        start: Effect.gen(function* () {
          for (const id of flows.keys()) stop(id)
          const clock = yield* Clock.Clock
          const flowId = `cloud_${clock.currentTimeMillisUnsafe().toString(36)}_${(made += 1)}`
          const flow: Flow = { state: { state: 'starting' } }
          flows.set(flowId, flow)
          flow.fiber = yield* background.fork('CloudAccount.signIn', signIn(flow), scope)
          return { flowId, state: flow.state }
        }),
        get: (flowId) => Effect.sync(() => flows.get(flowId)?.state ?? { state: 'failed', message: LEFT }),
        cancel: (flowId) => Effect.sync(() => stop(flowId)),
        signOut: Effect.gen(function* () {
          const session = yield* kept
          if (session !== null) yield* ask('/sign-out', { token: session.accessToken })
          yield* secrets.remove(SESSION).pipe(Effect.ignore)
        }),
      })
    }),
  )
}
