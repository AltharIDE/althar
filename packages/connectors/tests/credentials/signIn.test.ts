import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Fiber } from 'effect'
import { TestClock } from 'effect/testing'

import { makePkce } from '../../src/credentials/signIn'
import { type Answer, stubFetch } from '../stub'
import { authorizeUrl, awaitDeviceFlow, exchangeCode, refreshToken, startDeviceFlow } from '../held'

const START = Date.parse('1970-01-01T00:00:00.000Z')

describe('a device sign-in', () => {
  it.effect('gives the code and where to type it', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'POST',
          'https://github.com/login/device/code',
          {
            json: {
              device_code: 'dev',
              user_code: 'ABCD-1234',
              verification_uri: 'https://github.com/login/device',
              expires_in: 900,
              interval: 5,
            },
          },
        ],
      ])
      const authorization = yield* startDeviceFlow({
        product: 'github',
        fetch,
        codeUrl: 'https://github.com/login/device/code',
        clientId: 'Iv1.app',
      })
      assert.deepStrictEqual(authorization, {
        deviceCode: 'dev',
        userCode: 'ABCD-1234',
        verificationUri: 'https://github.com/login/device',
        verificationUriComplete: null,
        expiresAt: new Date(START + 900_000).toISOString(),
        interval: 5,
      })
      assert.deepStrictEqual(sent[0]?.body, { client_id: 'Iv1.app' })
      assert.strictEqual(sent[0]?.headers['content-type'], 'application/x-www-form-urlencoded')
    }),
  )

  it.effect('asks for a scope where the service wants one, and polls every 5 seconds unless told', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'POST',
          'https://gitlab.com/oauth/authorize_device',
          {
            json: {
              device_code: 'dev',
              user_code: 'XY',
              verification_uri: 'https://gitlab.com/oauth/device',
              verification_uri_complete: 'https://gitlab.com/oauth/device?user_code=XY',
              expires_in: 300,
            },
          },
        ],
      ])
      const authorization = yield* startDeviceFlow({
        product: 'gitlab',
        fetch,
        codeUrl: 'https://gitlab.com/oauth/authorize_device',
        clientId: 'app',
        scope: 'api',
      })
      assert.strictEqual(authorization.interval, 5)
      assert.strictEqual(authorization.verificationUriComplete, 'https://gitlab.com/oauth/device?user_code=XY')
      assert.deepStrictEqual(sent[0]?.body, { client_id: 'app', scope: 'api' })
    }),
  )

  const waiting = (answers: ReadonlyArray<Answer>, expiresIn = 900) => {
    let next = 0
    const { fetch, sent } = stubFetch([
      ['POST', 'https://github.com/login/oauth/access_token', () => answers[Math.min((next += 1) - 1, answers.length - 1)] ?? {}],
    ])
    const flow = awaitDeviceFlow({
      product: 'github',
      fetch,
      tokenUrl: 'https://github.com/login/oauth/access_token',
      clientId: 'Iv1.app',
      authorization: {
        deviceCode: 'dev',
        userCode: 'ABCD-1234',
        verificationUri: 'https://github.com/login/device',
        verificationUriComplete: null,
        expiresAt: new Date(START + expiresIn * 1000).toISOString(),
        interval: 5,
      },
    })
    return { flow, sent }
  }

  it.effect('waits while the person types the code, slower when asked, and ends with the token', () =>
    Effect.gen(function* () {
      const { flow, sent } = waiting([
        { json: { error: 'authorization_pending' } },
        { json: { error: 'slow_down', interval: 10 } },
        { json: { access_token: 'ghu_1', refresh_token: 'ghr_1', expires_in: 28_800, scope: '' } },
      ])
      const fiber = yield* Effect.forkChild(flow)
      yield* TestClock.adjust('5 seconds')
      yield* TestClock.adjust('5 seconds')
      assert.lengthOf(sent, 2)
      yield* TestClock.adjust('5 seconds')
      assert.lengthOf(sent, 2, 'asked to slow down, it waits 10 seconds')
      yield* TestClock.adjust('5 seconds')
      const token = yield* Fiber.join(fiber)
      assert.deepStrictEqual(token, {
        accessToken: 'ghu_1',
        refreshToken: 'ghr_1',
        expiresAt: new Date(START + 20_000 + 28_800_000).toISOString(),
        scope: '',
      })
      assert.deepStrictEqual(sent[0]?.body, {
        client_id: 'Iv1.app',
        device_code: 'dev',
        grant_type: 'urn:ietf:params:oauth:grant-type:device_code',
      })
    }),
  )

  it.effect('ends when the person says no, or the code expires', () =>
    Effect.gen(function* () {
      const denied = yield* Effect.forkChild(Effect.flip(waiting([{ json: { error: 'access_denied' } }]).flow))
      yield* TestClock.adjust('5 seconds')
      assert.strictEqual((yield* Fiber.join(denied)).reason, 'denied')
      const expired = yield* Effect.forkChild(Effect.flip(waiting([{ json: { error: 'expired_token' } }]).flow))
      yield* TestClock.adjust('5 seconds')
      assert.strictEqual((yield* Fiber.join(expired)).reason, 'expired')
      // The clock is at 10 seconds by now: the code expires 7 seconds on.
      const late = waiting([{ json: { error: 'authorization_pending' } }], 17)
      const timedOut = yield* Effect.forkChild(Effect.flip(late.flow))
      yield* TestClock.adjust('10 seconds')
      assert.strictEqual((yield* Fiber.join(timedOut)).reason, 'expired')
      assert.lengthOf(late.sent, 1, 'it stops asking once the code has expired')
    }),
  )

  it.effect('fails when the service answers with something other than a token', () =>
    Effect.gen(function* () {
      const odd = yield* Effect.forkChild(
        Effect.exit(waiting([{ json: { error: 'unsupported_grant_type', error_description: 'No' } }]).flow),
      )
      yield* TestClock.adjust('5 seconds')
      const exit = yield* Fiber.join(odd)
      assert.isTrue(Exit.isFailure(exit))
      const broken = yield* Effect.forkChild(Effect.exit(waiting([{ status: 503, text: 'down' }]).flow))
      yield* TestClock.adjust('5 seconds')
      assert.isTrue(Exit.isFailure(yield* Fiber.join(broken)))
      const garbled = yield* Effect.forkChild(Effect.exit(waiting([{ status: 401, text: 'nope' }]).flow))
      yield* TestClock.adjust('5 seconds')
      const garbledExit = yield* Fiber.join(garbled)
      assert.isTrue(Exit.isFailure(garbledExit))
    }),
  )

  it.effect('is unreachable when the network fails', () =>
    Effect.gen(function* () {
      const error = yield* Effect.flip(
        startDeviceFlow({ product: 'github', fetch: () => Promise.reject(new Error('offline')), codeUrl: 'https://x', clientId: 'a' }),
      )
      assert.strictEqual(error._tag === 'ConnectorFailed' ? error.reason : '', 'unreachable')
      const unreadable = yield* Effect.flip(
        startDeviceFlow({
          product: 'github',
          fetch: async () => ({ status: 200, text: () => Promise.reject(new Error('reset')) }) as unknown as Response,
          codeUrl: 'https://x',
          clientId: 'a',
        }),
      )
      assert.strictEqual(unreadable.reason, 'unreachable')
    }),
  )
})

describe('a refresh', () => {
  it.effect('renews the token, keeping a refresh token the service didn’t rotate', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        ['POST', 'https://github.com/login/oauth/access_token', { json: { access_token: 'ghu_2', expires_in: 60 } }],
      ])
      const token = yield* refreshToken({
        product: 'github',
        fetch,
        tokenUrl: 'https://github.com/login/oauth/access_token',
        clientId: 'Iv1.app',
        refreshToken: 'ghr_1',
      })
      assert.strictEqual(token.accessToken, 'ghu_2')
      assert.strictEqual(token.refreshToken, 'ghr_1')
      assert.deepStrictEqual(sent[0]?.body, { client_id: 'Iv1.app', grant_type: 'refresh_token', refresh_token: 'ghr_1' })
    }),
  )

  it.effect('says the person must sign in again when the refresh token is spent', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([['POST', 'https://github.com/login/oauth/access_token', { json: { error: 'invalid_grant' } }]])
      const error = yield* Effect.flip(
        refreshToken({
          product: 'github',
          fetch,
          tokenUrl: 'https://github.com/login/oauth/access_token',
          clientId: 'a',
          refreshToken: 'old',
        }),
      )
      assert.strictEqual(error.reason, 'unauthorized')
    }),
  )

  it.effect('takes the next of a service’s single-use refresh tokens, and says one spent is a sign-in to do again', () =>
    Effect.gen(function* () {
      const tokenUrl = 'https://auth.atlassian.com/oauth/token'
      const { fetch } = stubFetch([
        ['POST', tokenUrl, { json: { access_token: 'trello_2', refresh_token: 'refresh_2', expires_in: 3_600 } }],
      ])
      const renewed = yield* refreshToken({ product: 'trello', fetch, tokenUrl, clientId: 'trello-app', refreshToken: 'refresh_1' })
      assert.deepInclude(renewed, { accessToken: 'trello_2', refreshToken: 'refresh_2' })
      // Atlassian refuses a spent one with a 403, as unauthorized_client.
      const spent = stubFetch([
        ['POST', tokenUrl, { status: 403, json: { error: 'unauthorized_client', error_description: 'refresh_token is invalid' } }],
      ])
      const error = yield* Effect.flip(
        refreshToken({ product: 'trello', fetch: spent.fetch, tokenUrl, clientId: 'trello-app', refreshToken: 'refresh_1' }),
      )
      assert.deepInclude(error, { reason: 'unauthorized', message: 'refresh_token is invalid' })
    }),
  )
})

/** A pair always the same, RFC 7636's own (appendix B), so what is kept of a call with it is too. */
const PAIR = {
  verifier: 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk',
  challenge: 'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
  state: 'the-state-sent',
}

describe('a browser sign-in with PKCE', () => {
  it('carries a challenge only this process can answer', () => {
    const made = makePkce()
    assert.match(made.verifier, /^[A-Za-z0-9_-]{43}$/)
    assert.notStrictEqual(made.challenge, made.verifier)
    assert.notStrictEqual(makePkce().verifier, made.verifier)
    const pkce = PAIR
    const url = new URL(
      authorizeUrl({
        authorizeUrl: 'https://linear.app/oauth/authorize',
        clientId: 'lin',
        redirectUri: 'http://127.0.0.1:5000/callback',
        scope: 'read,write',
        pkce,
        extra: { prompt: 'consent' },
      }),
    )
    assert.strictEqual(url.origin + url.pathname, 'https://linear.app/oauth/authorize')
    assert.strictEqual(url.searchParams.get('code_challenge'), pkce.challenge)
    assert.strictEqual(url.searchParams.get('code_challenge_method'), 'S256')
    assert.strictEqual(url.searchParams.get('state'), pkce.state)
    assert.strictEqual(url.searchParams.get('prompt'), 'consent')
  })

  it.effect('redeems the code with the verifier', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'POST',
          'https://api.linear.app/oauth/token',
          { json: { access_token: 'lin_oauth', token_type: 'Bearer', expires_in: 86_400, scope: 'read write' } },
        ],
      ])
      const pkce = PAIR
      const token = yield* exchangeCode({
        product: 'linear',
        fetch,
        tokenUrl: 'https://api.linear.app/oauth/token',
        clientId: 'lin',
        redirectUri: 'http://127.0.0.1:5000/callback',
        code: 'code',
        pkce,
      })
      assert.strictEqual(token.accessToken, 'lin_oauth')
      assert.isNull(token.refreshToken)
      assert.deepStrictEqual(sent[0]?.body, {
        client_id: 'lin',
        grant_type: 'authorization_code',
        code: 'code',
        redirect_uri: 'http://127.0.0.1:5000/callback',
        code_verifier: pkce.verifier,
      })
    }),
  )
})

describe('a sign-in the service says little of', () => {
  const token = 'https://git.northwind.dev/oauth/token'
  const asking = (answer: Answer) =>
    refreshToken({
      product: 'gitlab',
      fetch: stubFetch([['POST', token, answer]]).fetch,
      tokenUrl: token,
      clientId: 'a',
      refreshToken: 'old',
    })

  it.effect('has a token with no end where none is said, and fails where there is neither a token nor why', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* asking({ json: { access_token: 'made-up-for-a-test', expires_in: null } }), {
        accessToken: 'made-up-for-a-test',
        refreshToken: 'old',
        expiresAt: null,
        scope: null,
      })
      const silent = yield* Effect.flip(asking({ json: {} }))
      assert.deepStrictEqual([silent.reason, silent.message], ['rejected', 'No token in the answer'])
      const page = yield* Effect.flip(asking({ status: 404, text: '<html>Not here</html>' }))
      assert.deepStrictEqual([page.reason, page.status], ['invalid_response', 404])
      const refused = yield* Effect.flip(asking({ status: 401, text: 'nope' }))
      assert.strictEqual(refused.reason, 'unauthorized')
    }),
  )

  it.effect('says nothing of an answer it can’t read that may have a token in it', () =>
    Effect.gen(function* () {
      const shaped = yield* Effect.flip(asking({ json: { access_token: { value: 'made-up-for-a-test' } } }))
      const broken = yield* Effect.flip(asking({ status: 502, text: '{"access_token":"made-up-for-a-test' }))
      assert.deepStrictEqual([shaped.reason, broken.reason], ['invalid_response', 'unreachable'])
      for (const { message } of [shaped, broken]) assert.strictEqual(message, 'The service’s answer couldn’t be read')
    }),
  )
})
