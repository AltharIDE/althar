import { createPublicKey, verify } from 'node:crypto'
import { tmpdir } from 'node:os'

import { describe, expect, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer, Queue, Stream } from 'effect'
import { TestClock } from 'effect/testing'

import { CloudAccount, CloudRefusal } from '../../src/connections/cloudAccount'
import { Secrets } from '../../src/connections/secrets'
import { RuntimeConfig } from '../../src/store/instance/config'
import { Live } from '../../src/store/instance/live'
import { onTestClock } from '../support/support'

interface Call {
  readonly path: string
  readonly method: string
  readonly body: Record<string, unknown> | null
  readonly bytes: number
  readonly authorization: string | null
}

/** The picture the cloud serves, as a PNG's first bytes. */
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])

/**
 * Althar Cloud's account, faked as its API answers: a session whose tokens rotate as they are renewed, who is signed
 * in, their picture, ways in, places and deletion, and the refusals a test sets.
 */
const cloud = () => {
  const kept = new Map<string, string>()
  const calls: Array<Call> = []
  const opened: Array<string> = []
  const state = {
    /** Which token pair is the session's now: access-N and refresh-N. */
    turn: 1,
    /** What the next renewal is refused with, as the cloud says it. */
    renewal: null as string | null,
    /** Every call is turned away as a session that ended. */
    ended: false,
    /** How many calls are turned away before the token is renewed. */
    turnedDown: 0,
    unreachable: false,
    /** Every call on the person's session is answered with this status and reason, as a cloud failing says it. */
    outage: null as { status: number; reason: string } | null,
    /** The person proved it is them with their passkey lately. */
    confirmed: false,
    /** Signed in already: signing in again is a new session, with tokens of its own. */
    signedIn: false,
    /**
     * A call held until a test lets it go: answered as the cloud stands when it is let go (`before`), or as it stood
     * when it came, its answer then held (`after`).
     */
    hold: null as { route: string; at: 'before' | 'after'; until: Promise<void> } | null,
    me: {
      id: 'act_1',
      name: 'Mara Okafor',
      handle: 'mara',
      email: 'mara@kestrel.dev',
      avatar: null as string | null,
      createdAt: '2026-12-01T09:00:00.000Z',
      deletion: null as { requestedAt: string; dueAt: string } | null,
    },
    sessions: [
      { id: 'ses_1', via: 'app', device: 'Mara’s MacBook Pro', method: 'passkey', signedInAt: '2026-12-02T09:00:00.000Z', current: true },
      { id: 'ses_2', via: 'app', device: 'build-box', method: 'saml', signedInAt: '2026-12-03T09:00:00.000Z', current: false },
      { id: 'ses_3', via: 'browser', device: null, method: 'github', signedInAt: '2026-12-04T09:00:00.000Z', current: false },
    ],
  }
  const tokens = () =>
    Response.json({
      accessToken: `access-${state.turn}`,
      refreshToken: `refresh-${state.turn}`,
      expiresIn: 600,
      person: 'act_1',
      session: 'ses_1',
      device: 'dev_1',
    })
  const refuse = (reason: string) => Response.json({ error: 'refused', reason }, { status: 403 })
  const done = () => new Response(null, { status: 204 })
  const fetch = async (url: string, init?: RequestInit) => {
    const path = new URL(url).pathname
    const method = init?.method ?? 'GET'
    const hold = state.hold?.route === `${method} ${path}` ? state.hold : null
    if (hold !== null) state.hold = null
    if (hold?.at === 'before') await hold.until
    const answer = answerOf(path, method, init)
    if (hold?.at === 'after') await hold.until
    return answer
  }
  const answerOf = (path: string, method: string, init?: RequestInit) => {
    const body = typeof init?.body === 'string' ? (JSON.parse(init.body) as Record<string, unknown>) : null
    const bytes = init?.body instanceof Uint8Array ? init.body.length : 0
    const authorization = new Headers(init?.headers).get('authorization')
    calls.push({ path, method, body, bytes, authorization })
    if (state.unreachable) throw new Error('getaddrinfo ENOTFOUND cloud.test')
    if (state.outage !== null && path.startsWith('/api/me'))
      return Response.json({ error: 'unavailable', reason: state.outage.reason }, { status: state.outage.status })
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
      if (body?.deviceCode !== undefined) {
        if (state.signedIn) state.turn += 1
        state.signedIn = true
        return tokens()
      }
      if (state.renewal !== null) return refuse(state.renewal)
      if (body?.refreshToken !== `refresh-${state.turn}`) return refuse('token_reused')
      state.turn += 1
      return tokens()
    }
    if (path.startsWith('/api/avatars/'))
      return path === `/api/avatars/${state.me.avatar}`
        ? new Response(PNG, { headers: { 'content-type': 'image/png' } })
        : new Response(null, { status: 404 })
    if (state.turnedDown > 0) {
      state.turnedDown -= 1
      return new Response(null, { status: 401 })
    }
    if (state.ended || authorization !== `Bearer access-${state.turn}`) return new Response(null, { status: 401 })
    const route = `${method} ${path}`
    switch (route) {
      case 'GET /api/me':
        return Response.json({ ...state.me, session: { id: 'ses_1', device: 'dev_1', amr: ['hwk'] } })
      case 'PATCH /api/me': {
        const handle = typeof body?.handle === 'string' ? body.handle.trim().toLowerCase() : undefined
        if (handle === 'admin') return refuse('handle_taken')
        if (handle !== undefined && !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(handle)) return refuse('malformed_handle')
        if (typeof body?.name === 'string') state.me.name = body.name.trim()
        if (handle !== undefined) state.me.handle = handle
        const { deletion: _deletion, ...profile } = state.me
        return Response.json(profile)
      }
      case 'PUT /api/me/avatar':
        if (bytes === 0) return new Response(null, { status: 422 })
        state.me.avatar = `avt_${state.turn}${calls.length}`
        return Response.json({ avatar: state.me.avatar })
      case 'DELETE /api/me/avatar':
        state.me.avatar = null
        return done()
      case 'GET /api/me/sign-in-methods':
        return Response.json({
          email: 'mara@kestrel.dev',
          passkeys: [{ credentialId: 'cred_1', name: 'iCloud Keychain', createdAt: '2026-12-02T09:00:00.000Z', lastUsedAt: null }],
          providers: [
            { provider: 'github', linkedAt: '2026-12-02T09:00:00.000Z' },
            { provider: 'gitlab', linkedAt: '2026-12-02T09:00:00.000Z' },
          ],
        })
      case 'DELETE /api/me/passkeys/cred_1':
      case 'DELETE /api/me/providers/github':
      case 'POST /api/me/deletion':
        if (!state.confirmed) return refuse('confirm_it_is_you')
        if (route !== 'POST /api/me/deletion') return done()
        state.me.deletion = { requestedAt: '2026-10-06T10:00:00.000Z', dueAt: '2026-11-05T10:00:00.000Z' }
        return Response.json(state.me.deletion)
      case 'DELETE /api/me/deletion':
        if (state.me.deletion === null) return refuse('not_found')
        state.me.deletion = null
        return done()
      case 'POST /api/me/confirm/options':
        return Response.json({ ceremony: 'cer_1', options: {}, url: 'https://cloud.test/confirm?ceremony=cer_1' })
      case 'GET /api/me/sessions':
        return Response.json(state.sessions.map((place) => ({ ...place, lastSeenAt: place.signedInAt })))
      case 'DELETE /api/me/sessions/ses_2':
        state.sessions = state.sessions.filter((place) => place.id !== 'ses_2')
        return done()
      case 'DELETE /api/me/sessions/ses_9':
        return refuse('not_found')
      case 'DELETE /api/me/sessions/ses_1':
        return done()
      case 'POST /api/sign-out':
        return done()
      default:
        throw new Error(`Unexpected request: ${route}`)
    }
  }
  const layer = CloudAccount.layer.pipe(
    Layer.provideMerge(Secrets.memory(kept)),
    Layer.provideMerge(Live.layer),
    Layer.provideMerge(
      Layer.succeed(RuntimeConfig, {
        worktreeRoot: tmpdir(),
        appVersion: 'test',
        deviceName: 'Mara’s MacBook Pro',
        accounts: true,
        cloudOrigin: 'https://cloud.test',
        fetch,
        openUrl: (link) => Effect.sync(() => (opened.push(link), true)),
      }),
    ),
  )
  return { kept, calls, opened, state, layer }
}

const settle = Effect.gen(function* () {
  for (let i = 0; i < 40; i += 1) yield* Effect.yieldNow
})
const after = (duration: Duration.Input) => Effect.andThen(TestClock.adjust(duration), settle)

/** Signed in, as the browser confirms the code. */
const signedIn = Effect.gen(function* () {
  const account = yield* CloudAccount
  const { flowId } = yield* account.start
  yield* settle
  yield* after(Duration.seconds(5))
  expect((yield* account.get(flowId)).state).toBe('done')
  return account
})
const refusalOf = <A, R>(effect: Effect.Effect<A, CloudRefusal, R>) => Effect.flip(effect)
/** A gate a held call waits at, and the way to open it. */
const gate = () => {
  let open = () => {}
  const until = new Promise<void>((resolve) => {
    open = resolve
  })
  return { until, open }
}
/** Another person, as the browser may be signed in to when the code is confirmed there. */
const LENA = { id: 'act_2', name: 'Lena Brandt', handle: 'lena', email: 'lena@kestrel.dev' }
const renewals = (calls: ReadonlyArray<Call>) => calls.filter((call) => call.path === '/api/token' && call.body?.refreshToken !== undefined)

describe('this computer’s Althar account, signed in', () => {
  it.effect('renews a token about to end once, signed by the device key, and keeps the new refresh token', () => {
    const { calls, kept, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      // Ten minutes on, the access token has ended: two calls at once renew it once between them.
      yield* TestClock.adjust(Duration.minutes(10))
      const [ways, places] = yield* Effect.all([account.ways, account.places], { concurrency: 'unbounded' })
      expect(ways.passkeys).toHaveLength(1)
      expect(places).toHaveLength(3)
      const renewed = renewals(calls)
      expect(renewed).toHaveLength(1)
      expect(renewed[0]?.body).toMatchObject({ grantType: 'refresh_token', refreshToken: 'refresh-1' })
      const publicKey = calls.find((call) => call.path === '/api/device/code')?.body?.device as { publicKey: string }
      const key = createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: publicKey.publicKey }, format: 'jwk' })
      const signature = Buffer.from(String(renewed[0]?.body?.signature), 'base64url')
      expect(verify(null, Buffer.from('althar.cloud.refresh.v1\nrefresh-1'), key, signature)).toBe(true)
      expect(calls.filter((call) => call.path === '/api/me/sessions').map((call) => call.authorization)).toEqual(['Bearer access-2'])
      expect(kept.get('cloud-session')).toContain('"refreshToken":"refresh-2"')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('signed out from elsewhere: says so, keeps who it was, and forgets the session and the key', () => {
    const { kept, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      state.renewal = 'session_ended'
      yield* TestClock.adjust(Duration.minutes(10))
      expect(yield* refusalOf(account.places)).toMatchObject({ why: 'signed_out' })
      expect(yield* account.account).toMatchObject({
        person: null,
        ended: { why: 'elsewhere', person: { name: 'Mara Okafor', handle: 'mara' }, aside: false },
      })
      expect([...kept.keys()]).toEqual(['cloud-ended'])

      // Put aside, the window's line goes; the account still says why.
      yield* account.putEndingAside
      expect((yield* account.account).ended).toMatchObject({ why: 'elsewhere', aside: true })
      // Signing in again, it goes.
      state.renewal = null
      yield* signedIn
      expect((yield* account.account).ended).toBeUndefined()
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('finds out on its own, every quarter of an hour, that the sign-in ran out', () => {
    const { calls, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      const events = yield* (yield* Live).listen
      // Still signed in: who they are is read again, and nothing changed, so the window isn't told.
      yield* after(Duration.minutes(15))
      expect(calls.filter((call) => call.path === '/api/me')).toHaveLength(2)
      state.renewal = 'token_expired'
      yield* after(Duration.minutes(15))
      expect((yield* account.account).ended?.why).toBe('ran_out')
      expect((yield* Queue.takeAll(events)).map((event) => event._tag)).toEqual(['CloudAccount'])
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('a token the cloud turned down is renewed, and the call made again', () => {
    const { calls, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      // Good for minutes more as kept, but turned down by the cloud: renewed, and asked again with the new one.
      state.turnedDown = 1
      const places = yield* account.places
      expect(places.map((place) => place.id)).toEqual(['ses_1', 'ses_2', 'ses_3'])
      expect(renewals(calls)).toHaveLength(1)
      expect(calls.filter((call) => call.path === '/api/me/sessions').map((call) => call.authorization)).toEqual([
        'Bearer access-1',
        'Bearer access-2',
      ])
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('changes the name and the handle, and says which handle was taken', () => {
    const { kept, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      expect(yield* refusalOf(account.changeProfile({ handle: ' Admin ' }))).toMatchObject({ why: 'handle_taken', handle: 'admin' })
      expect(yield* refusalOf(account.changeProfile({ handle: 'mara--o' }))).toMatchObject({ why: 'handle_malformed' })
      const person = yield* account.changeProfile({ name: 'Mara O.', handle: 'mara-o' })
      expect(person).toMatchObject({ name: 'Mara O.', handle: 'mara-o', email: 'mara@kestrel.dev' })
      expect((yield* account.account).person).toMatchObject({ name: 'Mara O.', handle: 'mara-o' })
      expect(kept.get('cloud-session')).toContain('"handle":"mara-o"')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('sends a picture as it is, shows it as the cloud serves it, and removes it', () => {
    const { calls, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      expect(yield* refusalOf(account.setPicture(new Uint8Array()))).toMatchObject({ why: 'picture_unreadable' })
      const person = yield* account.setPicture(new Uint8Array([1, 2, 3]))
      expect(calls.findLast((call) => call.method === 'PUT')?.bytes).toBe(3)
      expect(person.picture).toBe(`data:image/png;base64,${Buffer.from(PNG).toString('base64')}`)
      expect((yield* account.account).person?.picture).toBe(person.picture)
      expect((yield* account.removePicture).picture).toBeUndefined()
      expect((yield* account.account).person?.picture).toBeUndefined()
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('lists the ways in and where they’re signed in, leaving out what this release can’t name', () => {
    const { layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      expect(yield* account.ways).toEqual({
        email: 'mara@kestrel.dev',
        passkeys: [{ id: 'cred_1', name: 'iCloud Keychain', addedAt: '2026-12-02T09:00:00.000Z' }],
        providers: [{ provider: 'github', linkedAt: '2026-12-02T09:00:00.000Z' }],
        addPasskey: 'https://cloud.test/passkeys/new',
      })
      const places = yield* account.places
      expect(places[0]).toMatchObject({ id: 'ses_1', via: 'app', device: 'Mara’s MacBook Pro', method: 'passkey', here: true })
      expect(places[1]).toMatchObject({ id: 'ses_2', device: 'build-box', here: false })
      expect(places[1]).not.toHaveProperty('method')
      expect(places[2]).toMatchObject({ via: 'browser', method: 'github' })
      expect(places[2]).not.toHaveProperty('device')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('signs out elsewhere, and here signs this computer out', () => {
    const { calls, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      yield* account.endPlace('ses_2')
      expect((yield* account.places).map((place) => place.id)).toEqual(['ses_1', 'ses_3'])
      // One already ended is as asked.
      yield* account.endPlace('ses_9')
      yield* account.endPlace('ses_1')
      expect(yield* account.account).toEqual({ person: null })
      yield* settle
      expect(calls.at(-1)).toMatchObject({ path: '/api/sign-out' })
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('asks for proof before the riskiest changes, opens its page, and then deletes in thirty days, or not', () => {
    const { opened, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      expect(yield* refusalOf(account.scheduleDeletion('act_1'))).toMatchObject({ why: 'confirm' })
      expect(yield* refusalOf(account.removePasskey('cred_1'))).toMatchObject({ why: 'confirm' })
      expect(yield* account.confirm).toEqual({ page: 'https://cloud.test/confirm?ceremony=cer_1' })
      expect(opened.at(-1)).toBe('https://cloud.test/confirm?ceremony=cer_1')
      state.confirmed = true
      yield* account.unlinkProvider('github')
      expect(yield* account.scheduleDeletion('act_1')).toEqual({ dueAt: '2026-11-05T10:00:00.000Z' })
      expect((yield* account.account).person?.deletion).toEqual({ dueAt: '2026-11-05T10:00:00.000Z' })
      // A name changed meanwhile keeps the deletion, which the cloud's answer to it doesn't say.
      yield* account.changeProfile({ name: 'Mara' })
      expect((yield* account.account).person?.deletion).toEqual({ dueAt: '2026-11-05T10:00:00.000Z' })
      yield* account.cancelDeletion
      expect((yield* account.account).person?.deletion).toBeUndefined()
      // Nothing to cancel any more is as asked.
      yield* account.cancelDeletion
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('says which session is kept: a new sign-in or a sign-out moves it; a renewal or a profile edit leaves it', () => {
    const { calls, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const signedOut = yield* account.session
      yield* signedIn
      const first = yield* account.session
      expect(first).not.toBe(signedOut)
      // Its tokens renewed, and the person's name changed: the same session.
      yield* TestClock.adjust(Duration.minutes(10))
      yield* account.authorized('/me/sessions', { method: 'GET' })
      expect(calls.some((call) => call.path === '/api/token' && call.body?.refreshToken !== undefined)).toBe(true)
      yield* account.changeProfile({ name: 'Mara' })
      expect(yield* account.session).toBe(first)
      // Signed in again, as the same person: another session.
      yield* signedIn
      const second = yield* account.session
      expect(second).not.toBe(first)
      yield* account.signOut
      expect(yield* account.session).not.toBe(second)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('gives the rest of the runtime a call on the session, renewed as its own are, and says when nobody is signed in', () => {
    const { calls, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      expect(yield* account.authorized('/me/sessions', { method: 'GET' })).toEqual({ ok: false, reason: 'signed_out' })
      yield* signedIn
      yield* TestClock.adjust(Duration.minutes(10))
      const answered = yield* account.authorized('/me/sessions', { method: 'GET' })
      expect(answered.ok && Array.isArray(answered.body)).toBe(true)
      expect(calls.findLast((call) => call.path === '/api/me/sessions')?.authorization).toBe('Bearer access-2')
      // Refused as the cloud says it, with its status, unreached as null, and ended as signed out, which signs this
      // computer out.
      expect(yield* account.authorized('/me/deletion')).toEqual({ ok: false, reason: 'confirm_it_is_you', status: 403 })
      state.unreachable = true
      expect(yield* account.authorized('/me/sessions', { method: 'GET' })).toEqual({ ok: false, reason: null, status: null })
      state.unreachable = false
      // A cloud failing with a reason of its own still says it failed, by its status, so a caller asks again.
      state.outage = { status: 503, reason: 'service_unavailable' }
      expect(yield* account.authorized('/me/sessions', { method: 'GET' })).toEqual({
        ok: false,
        reason: 'service_unavailable',
        status: 503,
      })
      state.outage = null
      state.ended = true
      state.renewal = 'session_ended'
      expect(yield* account.authorized('/me/sessions', { method: 'GET' })).toEqual({ ok: false, reason: 'signed_out' })
      expect((yield* account.account).ended?.why).toBe('elsewhere')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('signs this computer out at once, unreached or slow, and ends the session at the cloud behind it', () => {
    const { calls, kept, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      // Slow: forgotten here before the cloud answers, its token renewed first where it ended.
      yield* TestClock.adjust(Duration.minutes(10))
      const slow = gate()
      state.hold = { route: 'POST /api/sign-out', at: 'before', until: slow.until }
      yield* account.signOut
      expect(yield* account.account).toEqual({ person: null })
      expect(kept.has('cloud-session')).toBe(false)
      slow.open()
      yield* settle
      expect(calls.findLast((call) => call.path === '/api/sign-out')?.authorization).toBe('Bearer access-2')
      // Unreached: signed out here all the same.
      state.renewal = null
      yield* signedIn
      state.unreachable = true
      yield* account.signOut
      expect(yield* account.account).toEqual({ person: null })
      expect(kept.has('cloud-session')).toBe(false)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('signs out without waiting on a renewal under way, which then keeps nothing and ends nothing', () => {
    const { calls, kept, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      // Ten minutes on, a read renews the token, and the cloud is slow to answer.
      yield* TestClock.adjust(Duration.minutes(10))
      const slow = gate()
      state.hold = { route: 'POST /api/token', at: 'before', until: slow.until }
      const reading = yield* Effect.forkChild(Effect.flip(account.places))
      yield* settle
      const out = yield* Effect.forkChild(account.signOut)
      yield* settle
      // Signed out here while the renewal still waits on the cloud.
      expect(kept.has('cloud-session')).toBe(false)
      expect(yield* account.account).toEqual({ person: null })
      yield* Fiber.join(out)
      // Answered late: renewed at the cloud, kept nowhere here, and nothing said to have ended elsewhere.
      slow.open()
      expect(yield* Fiber.join(reading)).toMatchObject({ why: 'signed_out' })
      yield* settle
      expect(kept.has('cloud-session')).toBe(false)
      expect(kept.has('cloud-ended')).toBe(false)
      expect(yield* account.account).toEqual({ person: null })
      // The session it renewed is ended at the cloud with its new token.
      expect(calls.filter((call) => call.path === '/api/sign-out').map((call) => call.authorization)).toEqual(['Bearer access-2'])
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('a call turned down after another account signed in meanwhile is neither renewed nor made again, and ends nothing', () => {
    const { calls, kept, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      state.confirmed = true
      // Deleting, slowly: the cloud reads it only after the browser signed this computer in to Lena's account.
      const slow = gate()
      state.hold = { route: 'POST /api/me/deletion', at: 'before', until: slow.until }
      const deleting = yield* Effect.forkChild(Effect.flip(account.scheduleDeletion('act_1')))
      yield* settle
      state.me = { ...state.me, ...LENA }
      yield* signedIn
      slow.open()
      expect(yield* Fiber.join(deleting)).toMatchObject({ why: 'another_account' })
      // Turned down as Mara's session, which ended: nothing renewed, nothing asked again, and Lena's left signed in.
      expect(renewals(calls)).toHaveLength(0)
      expect(calls.filter((call) => call.path === '/api/me/deletion')).toHaveLength(1)
      expect(state.me.deletion).toBeNull()
      expect((yield* account.account).person).toMatchObject({ id: 'act_2', name: 'Lena Brandt' })
      expect(kept.get('cloud-session')).toContain('"refreshToken":"refresh-2"')
      // Asked of Mara's account now, nothing is asked of the cloud.
      expect(yield* refusalOf(account.scheduleDeletion('act_1'))).toMatchObject({ why: 'another_account' })
      expect(yield* refusalOf(account.removePasskey('cred_1', 'act_1'))).toMatchObject({ why: 'another_account' })
      expect(yield* refusalOf(account.unlinkProvider('github', 'act_1'))).toMatchObject({ why: 'another_account' })
      expect(calls.filter((call) => call.method === 'DELETE' && call.path !== '/api/me/sessions/ses_1')).toHaveLength(0)
      expect(calls.filter((call) => call.path === '/api/me/deletion')).toHaveLength(1)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('a call turned down after the same person signed in again goes on, on the new session', () => {
    const { calls, state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      // Their places, slowly: the cloud reads them only after they signed in again, as proof, say.
      const slow = gate()
      state.hold = { route: 'GET /api/me/sessions', at: 'before', until: slow.until }
      const reading = yield* Effect.forkChild(account.places)
      yield* settle
      yield* signedIn
      slow.open()
      expect(yield* Fiber.join(reading)).toHaveLength(3)
      expect(renewals(calls)).toHaveLength(0)
      expect(calls.filter((call) => call.path === '/api/me/sessions').map((call) => call.authorization)).toEqual([
        'Bearer access-1',
        'Bearer access-2',
      ])
      expect((yield* account.account).person?.name).toBe('Mara Okafor')
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('who they are, read before a deletion is cancelled and answered after, doesn’t bring it back', () => {
    const { state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      state.confirmed = true
      yield* account.scheduleDeletion('act_1')
      // Read again, as every quarter of an hour: the cloud answers with the deletion, which reaches this computer late.
      const late = gate()
      state.hold = { route: 'GET /api/me', at: 'after', until: late.until }
      yield* after(Duration.minutes(15))
      yield* account.cancelDeletion
      expect((yield* account.account).person?.deletion).toBeUndefined()
      late.open()
      yield* settle
      expect((yield* account.account).person?.deletion).toBeUndefined()
      // Read again with nothing written meanwhile, it is kept as the cloud says.
      state.me.name = 'Mara O.'
      yield* after(Duration.minutes(15))
      expect((yield* account.account).person).toMatchObject({ name: 'Mara O.' })
      expect((yield* account.account).person?.deletion).toBeUndefined()
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('says each change to the rest of the runtime as it tells the window: signed in, ended elsewhere, signed out', () => {
    const { state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* CloudAccount
      const heard: Array<void> = []
      yield* Effect.forkChild(Stream.runForEach(account.changes, (change) => Effect.sync(() => heard.push(change))))
      yield* settle
      yield* signedIn
      expect(heard).toHaveLength(1)
      state.ended = true
      state.renewal = 'session_ended'
      expect(yield* account.authorized('/me/sessions', { method: 'GET' })).toEqual({ ok: false, reason: 'signed_out' })
      yield* settle
      expect(heard).toHaveLength(2)
      state.ended = false
      state.renewal = null
      yield* signedIn
      yield* account.signOut
      yield* settle
      expect(heard).toHaveLength(4)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.effect('unreached, it says so and stays signed in', () => {
    const { state, layer } = cloud()
    return Effect.gen(function* () {
      const account = yield* signedIn
      state.unreachable = true
      expect(yield* refusalOf(account.places)).toMatchObject({ why: 'unreachable' })
      yield* TestClock.adjust(Duration.minutes(10))
      expect(yield* refusalOf(account.ways)).toMatchObject({ why: 'unreachable' })
      expect((yield* account.account).person?.name).toBe('Mara Okafor')
      expect(yield* refusalOf(account.changeProfile({ name: 'Mara' }))).toBeInstanceOf(CloudRefusal)
    }).pipe(Effect.provide(layer), onTestClock)
  })
})
