import { ConnectorFailed, type ApiRequest, makeServiceApi } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { Connections } from '../../../src/connections/connections'
import { connected, ensureSuccess, readyAccount } from '../../../src/coordinator/tools/integrationSupport'

describe('integration responses and account checks', () => {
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

describe('the connection a tool names', () => {
  it.effect('passes over one of a product this Althar doesn’t know, and finds the others', () => {
    const one = (id: string, product: string) => ({
      id,
      product,
      name: product,
      webUrl: `https://${id}.test`,
      state: 'ready',
      workspace: null,
    })
    const connections = {
      list: Effect.succeed([one('newer', 'later'), one('ours', 'linear')]),
      adapters: () => Effect.succeed({ api: {} }),
    } as unknown as Connections['Service']
    return Effect.gen(function* () {
      for (const kind of ['tracker', 'linear', undefined] as const)
        assert.strictEqual((yield* connected(undefined, kind)).connection.id, 'ours')
      const refused = yield* Effect.flip(connected('newer'))
      assert.include(String(refused), 'Name one connected service')
    }).pipe(Effect.provideService(Connections, connections))
  })
})
