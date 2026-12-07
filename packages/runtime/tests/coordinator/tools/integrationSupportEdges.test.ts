import { type ApiRequest, type Product, products, type ServiceApi } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { ensureSuccess, readyAccount } from '../../../src/coordinator/tools/integrationSupport'

/** An API that only keeps what it is asked. */
const recording = () => {
  const asked: Array<ApiRequest> = []
  const api = {
    request: (request: ApiRequest) => {
      asked.push(request)
      return Effect.succeed({ status: 200, body: {}, next: null })
    },
  } as unknown as ServiceApi
  return { api, asked }
}

describe('checking that a service still knows the account before writing', () => {
  for (const [product, expected] of [
    ['linear', { query: 'query { viewer { id } }' }],
    ['github', { path: '/user' }],
    ['gitlab', { path: '/user' }],
    ['trello', { path: '/members/me' }],
    ['jira_cloud', { path: '/myself' }],
    ['jira_dc', { path: '/myself' }],
    ['bitbucket_cloud', { path: '/user' }],
  ] as const satisfies ReadonlyArray<readonly [Product, ApiRequest]>)
    it.effect(`asks ${products[product].name} who is signed in`, () =>
      Effect.gen(function* () {
        const { api, asked } = recording()
        assert.deepStrictEqual(yield* readyAccount(api, product), { state: 'ready' })
        assert.deepStrictEqual(asked, [expected])
      }),
    )

  it.effect('uses the adapter’s own account read where it has one', () =>
    Effect.gen(function* () {
      const { api, asked } = recording()
      assert.deepStrictEqual(yield* readyAccount(api, 'github', makeFakeService().account), { state: 'ready' })
      assert.lengthOf(asked, 0)
    }),
  )
})

describe('reading whether a write was applied', () => {
  it.effect('takes a service saying it did not apply the change as one that didn’t happen', () =>
    Effect.gen(function* () {
      const refused = yield* Effect.flip(ensureSuccess({ status: 200, body: { data: null, result: { success: false } }, next: null }))
      assert.strictEqual(refused._tag, 'ActionNotPerformed')
    }),
  )

  for (const body of [null, 'created', [], { result: { success: true } }, { result: null, id: 'saved' }])
    it.effect(`passes on ${JSON.stringify(body)} as the service answered it`, () =>
      Effect.gen(function* () {
        const answer = { status: 200, body, next: null }
        assert.strictEqual(yield* ensureSuccess(answer), JSON.stringify(answer))
      }),
    )
})
