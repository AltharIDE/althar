import { ConnectorFailed, type ApiRequest, makeServiceApi } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Schema } from 'effect'

import { decode, ensureSuccess, readyAccount } from '../src/integrationSupport'

describe('integration responses and account checks', () => {
  it.effect('returns a refusal when an integration’s arguments are of the wrong type', () =>
    Effect.gen(function* () {
      const input = Schema.Struct({ issue: Schema.String })
      const error = yield* Effect.flip(decode(input, { issue: 17 }))
      assert.strictEqual(error._tag, 'ToolRefused')
      assert.include(error.message, 'do not match this tool’s input')
      assert.deepStrictEqual(yield* decode(input, { issue: 'MER-17' }), { issue: 'MER-17' })
    }),
  )

  it.effect('reports explicit failure from the service and preserves all kinds of successful replies', () =>
    Effect.gen(function* () {
      const failed = yield* Effect.flip(ensureSuccess({ status: 200, next: null, body: { result: { success: false } } }))
      assert.strictEqual(failed._tag, 'ActionNotPerformed')
      assert.include(failed.message, 'did not apply the requested change')
      for (const body of [null, 'done', { result: null, total: 1, issue: { id: 'MER-17' }, saved: { success: true } }]) {
        const response = { status: 200, body, next: '/next' }
        assert.deepStrictEqual(JSON.parse(yield* ensureSuccess(response)), response)
      }
    }),
  )

  it.effect('uses each service’s own account probe and honors an adapter’s sign-in refusal', () =>
    Effect.gen(function* () {
      const asked: Array<ApiRequest> = []
      const client = makeServiceApi('github', {
        apiUrl: 'https://api.github.test',
        webUrl: 'https://github.test',
        credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
        fetch: async () => {
          throw new Error('Account requests are recorded by the stand-in')
        },
      })
      const api = {
        ...client,
        request: (request: ApiRequest) =>
          Effect.sync(() => {
            asked.push(request)
            return { status: 200, body: { id: 'me' }, next: null }
          }),
      }
      for (const product of ['linear', 'github', 'gitlab', 'trello', 'jira_cloud', 'clickup'] as const) {
        assert.deepStrictEqual(yield* readyAccount(api, product), { state: 'ready' })
      }
      const failure = new ConnectorFailed({ product: 'github', reason: 'unauthorized', message: 'Sign in again' })
      assert.strictEqual(yield* Effect.flip(readyAccount(api, 'github', Effect.fail(failure))), failure)
      assert.deepStrictEqual(asked, [
        { query: 'query { viewer { id } }' },
        { path: '/user' },
        { path: '/user' },
        { path: '/members/me' },
        { path: '/myself' },
        { path: '/user' },
      ])
    }),
  )
})
