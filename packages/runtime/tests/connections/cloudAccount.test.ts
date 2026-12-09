import { createPublicKey, verify } from 'node:crypto'
import { tmpdir } from 'node:os'

import type { CloudSignInState } from '@althar/contracts'
import { describe, expect, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer } from 'effect'
import { TestClock } from 'effect/testing'

import { CloudAccount } from '../../src/connections/cloudAccount'
import { Secrets } from '../../src/connections/secrets'
import { RuntimeConfig } from '../../src/store/instance/config'
import { Live } from '../../src/store/instance/live'
import { onTestClock } from '../support/support'

/** What the fake cloud answers a poll with, in turn; the last one stays. */
type Poll = 'pending' | 'slow' | 'tokens' | 'denied' | 'expired' | 'odd'

interface Call {
  readonly path: string
  readonly method: string
  readonly body: Record<string, unknown> | null
  readonly authorization: string | null
}

/** Althar Cloud's sign-in by a code, faked as its API answers: the code, each poll in turn, and who is signed in. */
const cloud = (options: { readonly polls?: ReadonlyArray<Poll>; readonly unreachable?: boolean; readonly accounts?: boolean } = {}) => {
  const kept = new Map<string, string>()
  const calls: Array<Call> = []
  const opened: Array<string> = []
  const polls = [...(options.polls ?? ['pending', 'tokens'])]
  /** Calls the cloud holds, by path, until their promise settles: an answer that comes late. */
  const holds = new Map<string, Promise<void>>()
  /** What the cloud answers, which a test changes: the tokens it hands out, and who is signed in. */
  const answers = {
    accessToken: 'access-1',
    refreshToken: 'refresh-1',
    me: { id: 'per_1', name: 'Mara Okafor', handle: 'mara', email: 'mara@kestrel.dev', avatar: null as string | null },
  }
  const fetch = async (url: string, init?: RequestInit) => {
    const path = new URL(url).pathname
    const body = typeof init?.body === 'string' ? (JSON.parse(init.body) as Record<string, unknown>) : null
    calls.push({ path, method: init?.method ?? 'GET', body, authorization: new Headers(init?.headers).get('authorization') })
    await holds.get(path)
    if (path.startsWith('/api/avatars/')) return new Response(new Uint8Array([1, 2, 3]), { headers: { 'content-type': 'image/png' } })
    if (options.unreachable === true) throw new Error('getaddrinfo ENOTFOUND cloud.test')
    if (path === '/api/device/code')
      return Response.json({
        deviceCode: 'secret-device-code',
        userCode: 'KX4-27Q',
        verificationUri: 'https://cloud.test/device',
        verificationUriComplete: 'https://cloud.test/device?code=KX4-27Q',
        expiresIn: 600,
        interval: 5,
      })
    if (path === '/api/token') {
      const answer = polls.length > 1 ? polls.shift() : polls[0]
      if (answer === 'tokens')
        return Response.json({
          accessToken: answers.accessToken,
          refreshToken: answers.refreshToken,
          expiresIn: 600,
          person: 'per_1',
          session: 'ses_1',
          device: 'dev_1',
        })
      const reason = {
        pending: 'authorization_pending',
        slow: 'slow_down',
        denied: 'access_denied',
        expired: 'expired_token',
        odd: 'bad_signature',
      }[answer ?? 'pending']
      return Response.json({ reason }, { status: 403 })
    }
    if (path === '/api/me') return Response.json(answers.me)
    if (path === '/api/sign-out') return new Response(null, { status: 204 })
    throw new Error(`Unexpected request: ${url}`)
  }
  const layer = CloudAccount.layer.pipe(
    Layer.provideMerge(Secrets.memory(kept)),
    Layer.provideMerge(Live.layer),
    Layer.provideMerge(
      Layer.succeed(RuntimeConfig, {
        worktreeRoot: tmpdir(),
        appVersion: 'test',
        deviceName: 'Mara’s MacBook Pro',
        accounts: options.accounts ?? true,
        cloudOrigin: 'https://cloud.test/',
        fetch,
        openUrl: (link) => Effect.sync(() => (opened.push(link), true)),
      }),
    ),
  )
  return { kept, calls, opened, holds, answers, layer }
}

/** Lets the sign-in's fiber run as far as it can before the next tick of the clock. */
const settle = Effect.gen(function* () {
  for (let i = 0; i < 20; i += 1) yield* Effect.yieldNow
})
const after = (seconds: number) => Effect.andThen(TestClock.adjust(Duration.seconds(seconds)), settle)
const stateOf = (flowId: string) =>
  Effect.gen(function* () {
    return yield* (yield* CloudAccount).get(flowId)
  })
/** The public key a call to begin a sign-in gave. */
const keyOf = (call: Call | undefined): string => {
  const device = call?.body?.device
  return typeof device === 'object' && device !== null && 'publicKey' in device ? String(device.publicKey) : ''
}
const polledOf = (calls: ReadonlyArray<Call>) => calls.filter((call) => call.path === '/api/token')

describe('this computer’s Althar account', () => {
  it.effect('shows the cloud’s code, opens its page, and signs in once the browser confirms it', () => {
    const { calls, opened, kept, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      expect(yield* account.account).toEqual({ person: null })
      const { flowId, state } = yield* account.start
      expect(state).toEqual({ state: 'starting' })
      yield* settle
      const shown = (yield* stateOf(flowId)) as Extract<CloudSignInState, { state: 'code' }>
      expect(shown).toMatchObject({
        state: 'code',
        code: 'KX4-27Q',
        page: 'https://cloud.test/device',
        link: 'https://cloud.test/device?code=KX4-27Q',
      })
      expect(opened).toEqual(['https://cloud.test/device?code=KX4-27Q'])
      // Asked as the desktop, on this computer's device key and name, at the origin given.
      const asked = calls[0]
      expect(asked?.path).toBe('/api/device/code')
      expect(asked?.body).toMatchObject({ client: 'desktop', device: { name: 'Mara’s MacBook Pro' } })
      const publicKey = keyOf(asked)
      expect(publicKey).toMatch(/^[\w-]{43}$/)

      // Not yet: it waits its interval, and asks again.
      yield* after(5)
      expect(yield* stateOf(flowId)).toMatchObject({ state: 'code' })
      yield* after(5)
      expect(yield* stateOf(flowId)).toEqual({
        state: 'done',
        person: { id: 'per_1', name: 'Mara Okafor', email: 'mara@kestrel.dev', handle: 'mara' },
      })

      // Each poll is signed by the device key, over the cloud's own words for it, and names the grant.
      const key = createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: publicKey }, format: 'jwk' })
      for (const poll of polledOf(calls)) {
        expect(poll.body).toMatchObject({ grantType: 'urn:ietf:params:oauth:grant-type:device_code', deviceCode: 'secret-device-code' })
        const signature = Buffer.from(String(poll.body?.signature), 'base64url')
        expect(verify(null, Buffer.from('althar.cloud.device.v1\nsecret-device-code'), key, signature)).toBe(true)
      }
      // Who it is, asked with the session's token, and kept: the window reads it with no call to the cloud.
      expect(calls.find((call) => call.path === '/api/me')?.authorization).toBe('Bearer access-1')
      const before = calls.length
      expect(yield* account.account).toEqual({ person: { id: 'per_1', name: 'Mara Okafor', email: 'mara@kestrel.dev', handle: 'mara' } })
      expect(calls.length).toBe(before)
      // The tokens and the key are secrets; nothing of them is in what the window reads.
      expect([...kept.keys()].sort()).toEqual(['cloud-device-key', 'cloud-session'])
      expect(JSON.stringify(yield* account.account)).not.toContain('access-1')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('signs in again on the same device key, and signs out with the session’s token', () => {
    const { calls, kept, layer } = cloud({ polls: ['tokens'] })
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const first = yield* account.start
      yield* settle
      yield* after(5)
      expect((yield* stateOf(first.flowId)).state).toBe('done')
      const second = yield* account.start
      yield* settle
      yield* after(5)
      expect((yield* stateOf(second.flowId)).state).toBe('done')
      const keys = calls.filter((call) => call.path === '/api/device/code').map(keyOf)
      expect(keys).toHaveLength(2)
      expect(keys[0]).toBe(keys[1])

      yield* account.signOut
      expect(yield* account.account).toEqual({ person: null })
      // Ended at the cloud behind it.
      yield* settle
      expect(calls.at(-1)).toMatchObject({ path: '/api/sign-out', method: 'POST', authorization: 'Bearer access-1' })
      // The device key stays, so this computer is the same device when it signs in again.
      expect([...kept.keys()]).toEqual(['cloud-device-key'])
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect.each([
    { polls: ['denied'], ends: { state: 'stopped' } },
    { polls: ['expired'], ends: { state: 'expired' } },
    { polls: ['odd'], ends: { state: 'failed', message: 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.' } },
  ] as const)('ends as the cloud says: $ends.state', ({ polls, ends }) => {
    const { kept, layer } = cloud({ polls })
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const { flowId } = yield* account.start
      yield* settle
      yield* after(5)
      expect(yield* stateOf(flowId)).toEqual(ends)
      expect(kept.has('cloud-session')).toBe(false)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('waits longer each time the cloud says it polls too soon', () => {
    const { calls, layer } = cloud({ polls: ['slow', 'pending', 'tokens'] })
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const { flowId } = yield* account.start
      yield* settle
      yield* after(5)
      expect(polledOf(calls)).toHaveLength(1)
      // Five seconds more than before: nothing at five, the next at ten.
      yield* after(5)
      expect(polledOf(calls)).toHaveLength(1)
      yield* after(5)
      expect(polledOf(calls)).toHaveLength(2)
      yield* after(10)
      expect((yield* stateOf(flowId)).state).toBe('done')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('says the code ran out once its time passes, without asking again', () => {
    const { calls, layer } = cloud({ polls: ['pending'] })
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const { flowId } = yield* account.start
      yield* settle
      yield* after(600)
      expect(yield* stateOf(flowId)).toEqual({ state: 'expired' })
      const polled = polledOf(calls).length
      yield* after(60)
      expect(polledOf(calls).length).toBe(polled)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('says in words when the cloud can’t be reached', () => {
    const { layer } = cloud({ unreachable: true })
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const { flowId } = yield* account.start
      yield* settle
      expect(yield* stateOf(flowId)).toEqual({
        state: 'failed',
        message: 'Althar couldn’t reach Althar Cloud. Check your connection, and try again.',
      })
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('stops asking once cancelled, and a new sign-in stops the one before', () => {
    const { calls, layer } = cloud({ polls: ['pending'] })
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const first = yield* account.start
      yield* settle
      const second = yield* account.start
      yield* settle
      expect(yield* stateOf(first.flowId)).toEqual({ state: 'failed', message: 'This sign-in was left.' })
      yield* account.cancel(second.flowId)
      yield* after(30)
      expect(polledOf(calls)).toHaveLength(0)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  describe('behind its feature flag, off', () => {
    it.effect('reaches nothing, and leaves a session kept from before as it was', () => {
      const { calls, opened, kept, layer } = cloud({ polls: ['tokens'] })
      return Effect.gen(function* () {
        const account = yield* CloudAccount
        // Signed in while accounts were on, as a developer's computer is.
        const { flowId } = yield* account.start
        yield* settle
        yield* after(5)
        expect((yield* stateOf(flowId)).state).toBe('done')
        const was = new Map(kept)
        const before = calls.length

        yield* account.turn(false)
        expect(yield* account.on).toBe(false)
        // Nobody reads as signed in, and nothing of the account can be asked or changed.
        expect(yield* account.account).toEqual({ person: null })
        const off = yield* account.start
        expect(off.state).toEqual({ state: 'failed', message: 'Althar accounts aren’t available yet.' })
        expect(yield* account.get(off.flowId)).toEqual({ state: 'failed', message: 'Althar accounts aren’t available yet.' })
        expect((yield* Effect.flip(account.changeProfile({ name: 'Mara' }))).why).toBe('signed_out')
        expect((yield* Effect.flip(account.places)).why).toBe('signed_out')
        expect((yield* Effect.flip(account.scheduleDeletion('per_1'))).why).toBe('signed_out')
        expect(yield* account.authorized('/relay/pass')).toEqual({ ok: false, reason: 'signed_out' })
        // Signing out, or putting a line aside, forgets nothing.
        yield* account.signOut
        yield* account.putEndingAside
        // Nor is who is signed in read again, however long it runs.
        yield* after(60 * 60)
        expect(calls.length).toBe(before)
        expect(opened).toHaveLength(1)
        expect(kept).toEqual(was)

        // On again: the same session, its token renewed as an hour has gone, and who it is read again at once.
        yield* account.turn(true)
        yield* settle
        expect(yield* account.account).toMatchObject({ person: { id: 'per_1', name: 'Mara Okafor' } })
        expect(calls.slice(before).map((call) => call.path)).toEqual(['/api/token', '/api/me'])
        expect(calls.at(-2)?.body).toMatchObject({ grantType: 'refresh_token', refreshToken: 'refresh-1' })
      }).pipe(Effect.provide(layer), onTestClock)
    })

    it.effect('keeps nothing of an answer that comes after it is turned off, and asks nothing more', () => {
      const { calls, kept, holds, answers, layer } = cloud({ polls: ['tokens'] })
      return Effect.gen(function* () {
        const account = yield* CloudAccount
        const { flowId } = yield* account.start
        yield* settle
        yield* after(5)
        expect((yield* stateOf(flowId)).state).toBe('done')
        // A quarter of an hour on, who is signed in is read again, its token renewed first: the cloud holds the read.
        let answer = () => {}
        holds.set('/api/me', new Promise<void>((resolve) => (answer = resolve)))
        answers.me = { ...answers.me, name: 'Mara O.', avatar: 'av_2' }
        yield* after(15 * 60)
        expect(calls.at(-1)?.path).toBe('/api/me')
        const was = new Map(kept)
        const before = calls.length

        // Turned off while the cloud answers: what it says isn't kept, and its picture isn't asked for.
        yield* account.turn(false)
        holds.clear()
        answer()
        yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 0)))
        yield* settle
        expect(kept).toEqual(was)
        expect(calls.slice(before)).toEqual([])

        // On again: read again, and kept.
        yield* account.turn(true)
        yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 0)))
        yield* settle
        expect(yield* account.account).toMatchObject({ person: { name: 'Mara O.' } })
        expect(calls.slice(before).map((call) => call.path)).toEqual(['/api/me', '/api/avatars/av_2'])
      }).pipe(Effect.provide(layer), onTestClock)
    })

    it.effect('keeps a renewal the cloud took as it was turned off, so the session works when it is on again', () => {
      const { calls, kept, holds, answers, layer } = cloud({ polls: ['tokens'] })
      return Effect.gen(function* () {
        const account = yield* CloudAccount
        const { flowId } = yield* account.start
        yield* settle
        yield* after(5)
        expect((yield* stateOf(flowId)).state).toBe('done')
        // The renewal a quarter of an hour on, held at the cloud, which rotates the refresh token.
        let answer = () => {}
        holds.set('/api/token', new Promise<void>((resolve) => (answer = resolve)))
        answers.accessToken = 'access-2'
        answers.refreshToken = 'refresh-2'
        yield* after(15 * 60)
        expect(calls.at(-1)?.body).toMatchObject({ grantType: 'refresh_token', refreshToken: 'refresh-1' })
        const before = calls.length

        yield* account.turn(false)
        holds.clear()
        answer()
        yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 0)))
        yield* settle
        // The new tokens are kept, as the old refresh token works no more; nothing more is asked.
        expect(JSON.parse(kept.get('cloud-session') ?? '{}')).toMatchObject({ accessToken: 'access-2', refreshToken: 'refresh-2' })
        expect(calls.slice(before)).toEqual([])

        // On again, the renewed session is the one used.
        yield* account.turn(true)
        yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 0)))
        yield* settle
        expect(calls.slice(before).map((call) => [call.path, call.authorization])).toEqual([['/api/me', 'Bearer access-2']])
      }).pipe(Effect.provide(layer), onTestClock)
    })

    it.effect('keeps a renewal the cloud took for the relay’s call, though the relay stopped waiting as it was turned off', () => {
      const { calls, kept, holds, answers, layer } = cloud({ polls: ['tokens'] })
      return Effect.gen(function* () {
        const account = yield* CloudAccount
        const { flowId } = yield* account.start
        yield* settle
        yield* after(5)
        expect((yield* stateOf(flowId)).state).toBe('done')
        // Eleven minutes on, the access token has run out: the relay's call for its pass renews it first, held at the cloud.
        yield* TestClock.adjust(Duration.minutes(11))
        let answer = () => {}
        holds.set('/api/token', new Promise<void>((resolve) => (answer = resolve)))
        answers.accessToken = 'access-2'
        answers.refreshToken = 'refresh-2'
        const asking = yield* Effect.forkChild(account.authorized('/me/computers/home_1/relay-pass', { method: 'POST' }))
        yield* settle
        expect(calls.at(-1)?.body).toMatchObject({ grantType: 'refresh_token', refreshToken: 'refresh-1' })
        const before = calls.length

        // Accounts go off, and the relay stops waiting for its pass.
        yield* account.turn(false)
        yield* Fiber.interrupt(asking)
        holds.clear()
        answer()
        yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 0)))
        yield* settle
        // The cloud rotated the refresh token: the new pair is kept, and the pass isn't asked for.
        expect(JSON.parse(kept.get('cloud-session') ?? '{}')).toMatchObject({ accessToken: 'access-2', refreshToken: 'refresh-2' })
        expect(calls.slice(before)).toEqual([])
      }).pipe(Effect.provide(layer), onTestClock)
    })

    it.effect('starts off unless the host turns it on, and stops a sign-in under way as it goes off', () => {
      const { calls, kept, layer } = cloud({ polls: ['pending'], accounts: false })
      return Effect.gen(function* () {
        const account = yield* CloudAccount
        expect(yield* account.on).toBe(false)
        yield* account.start
        yield* after(30)
        expect(calls).toHaveLength(0)

        yield* account.turn(true)
        const { flowId } = yield* account.start
        yield* settle
        expect((yield* stateOf(flowId)).state).toBe('code')
        yield* account.turn(false)
        yield* after(30)
        expect(polledOf(calls)).toHaveLength(0)
        // The device key made for it stays; no session was kept.
        expect([...kept.keys()]).toEqual(['cloud-device-key'])
      }).pipe(Effect.provide(layer), onTestClock)
    })
  })
})
