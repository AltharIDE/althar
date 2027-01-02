import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { stubFetch } from '../stub'
import { makeServiceApi, prepareApi } from '../held'

describe('authenticated service calls', () => {
  it.effect('reaches Jira Agile and service-desk APIs without allowing arbitrary roots or origins', () =>
    Effect.gen(function* () {
      for (const product of ['jira_cloud', 'jira_dc'] as const) {
        const root = `https://jira.test/company/rest/api/${product === 'jira_cloud' ? '3' : '2'}`
        assert.strictEqual(
          (yield* prepareApi(product, root, { namespace: 'agile', path: '/board/7/sprint' })).url,
          'https://jira.test/company/rest/agile/1.0/board/7/sprint',
        )
        assert.strictEqual(
          (yield* prepareApi(product, root, { namespace: 'service_desk', path: '/request' })).url,
          'https://jira.test/company/rest/servicedeskapi/request',
        )
        assert.strictEqual(
          (yield* Effect.flip(prepareApi(product, root, { namespace: 'agile', path: '/../../api/3/user' }))).reason,
          'rejected',
        )
      }
      assert.strictEqual(
        (yield* Effect.flip(prepareApi('github', 'https://api.github.com', { namespace: 'agile', path: '/board' }))).reason,
        'rejected',
      )
    }),
  )
  it.effect('keeps credentials on the connected origin and returns a next page without truncating its JSON', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        [
          'GET',
          'https://api.github.com/repos/a/b/issues?page=1',
          {
            json: [{ body: 'x'.repeat(2000) }],
            headers: { link: '<https://api.github.com/repos/a/b/issues?page=2>; rel="next"' },
          },
        ],
      ])
      const api = makeServiceApi('github', {
        fetch,
        apiUrl: 'https://api.github.com',
        webUrl: 'https://github.com',
        credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
      })
      const answer = yield* api.request({ path: '/repos/a/b/issues?page=1' })
      assert.deepStrictEqual(answer.body, [{ body: 'x'.repeat(2000) }])
      assert.strictEqual(answer.next, '/repos/a/b/issues?page=2')
      assert.strictEqual(sent[0]?.headers.authorization, 'Bearer test-token')
      assert.strictEqual(sent[0]?.redirect, 'manual')
    }),
  )

  it.effect('reads a page whose next one has no address that can be read as the last', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([
        ['GET', 'https://api.github.com/repos/a/b/issues', { json: [1], headers: { link: '<https://>; rel="next"' } }],
      ])
      const api = makeServiceApi('github', {
        fetch,
        apiUrl: 'https://api.github.com',
        webUrl: 'https://github.com',
        credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
      })
      assert.deepStrictEqual(yield* api.request({ path: '/repos/a/b/issues' }), { status: 200, body: [1], next: null })
    }),
  )

  it.effect('refuses URL escapes and protected API families before sending anything', () =>
    Effect.gen(function* () {
      for (const path of [
        'https://evil.test/x',
        '//evil.test/x',
        '/repos/a/b/../secrets',
        '/repos/a/b/%252e%252e/secrets',
        '/repos/a/b/actions/secrets',
        '/repos/a/b/hooks',
        '/repos/a/b/%5csecrets',
        '/repos/a/b/%00secret',
      ]) {
        assert.strictEqual((yield* Effect.flip(prepareApi('github', 'https://api.github.com', { path }))).reason, 'rejected')
      }
      for (const path of [
        '/repos/a/b/contents/a.ts',
        '/repos/a/b/check-runs',
        '/repos/a/b/statuses/abc',
        '/repos/a/b/branches/main/protection',
        '/repositories/a/b/pullrequests/1/request-changes',
        '/projects/A/repos/b/pull-requests/1/participants/me',
        '/projects/a%2Fb',
      ]) {
        assert.strictEqual(
          (yield* Effect.flip(prepareApi('github', 'https://api.github.com', { method: 'POST', path }))).reason,
          'rejected',
        )
      }
    }),
  )

  it.effect('parses GraphQL operations, aliases and fragments rather than trusting an HTTP method or a claimed read', () =>
    Effect.gen(function* () {
      assert.isFalse((yield* prepareApi('linear', 'https://api.linear.app', { query: 'query { issues { nodes { id } } }' })).write)
      assert.isTrue(
        (yield* prepareApi('linear', 'https://api.linear.app', {
          query: 'mutation { issueUpdate(id: "x", input: { title: "New" }) { success } }',
        })).write,
      )
      for (const query of [
        'query { viewer { ...Hidden } } fragment Hidden on User { token: apiKeys { nodes { id } } }',
        'mutation { okay: createCommitOnBranch(input: {}) { clientMutationId } }',
        'mutation { okay: updateRepository(input: {}) { clientMutationId } }',
        'mutation { mergeRequestRequestChanges(input: { projectPath: "a/b", iid: "1" }) { errors } }',
        'mutation { first: issueUpdate(id: "a", input: {}) { success } second: issueUpdate(id: "b", input: {}) { success } }',
        'query A { viewer { id } } mutation B { issueDelete(id: "x") { success } }',
        'subscription { issue { id } }',
        'not graphql',
      ]) {
        assert.strictEqual((yield* Effect.flip(prepareApi('linear', 'https://api.linear.app', { query }))).reason, 'rejected')
      }
    }),
  )

  it.effect('treats an oversized write response as uncertain and keeps self-hosted API roots', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([['POST', 'https://api.github.com/repos/a/b/issues', { json: { text: 'x'.repeat(4 * 1024 * 1024) } }]])
      const api = makeServiceApi('github', {
        fetch,
        apiUrl: 'https://api.github.com',
        webUrl: 'https://github.com',
        credential: Effect.succeed({ kind: 'bearer', token: 't' }),
      })
      assert.strictEqual(
        (yield* Effect.flip(api.request({ method: 'POST', path: '/repos/a/b/issues', body: { title: 'Created' } }))).reason,
        'invalid_response',
      )
      assert.strictEqual(
        (yield* prepareApi('gitlab', 'https://gitlab.test/team/api/v4', { query: 'query { currentUser { id } }' })).url,
        'https://gitlab.test/team/api/graphql',
      )
      assert.strictEqual(
        (yield* prepareApi('github', 'https://github.test/api/v3', { query: 'query { viewer { id } }' })).url,
        'https://github.test/api/graphql',
      )
      assert.strictEqual(
        (yield* prepareApi('github', `https://github.test/api/v3${'/'.repeat(20000)}`, { path: '/user' })).url,
        'https://github.test/api/v3/user',
      )
    }),
  )

  it.effect('does not follow a redirect or report a partial GraphQL mutation as successful', () =>
    Effect.gen(function* () {
      const { fetch, sent } = stubFetch([
        ['GET', 'https://api.github.com/issues', { status: 302, headers: { location: 'https://evil.test/' } }],
        ['POST', 'https://api.github.com/graphql', { json: { data: { changed: null }, errors: [{ message: 'failed' }] } }],
      ])
      const api = makeServiceApi('github', {
        fetch,
        apiUrl: 'https://api.github.com',
        webUrl: 'https://github.com',
        credential: Effect.succeed({ kind: 'bearer', token: 't' }),
      })
      yield* Effect.flip(api.request({ path: '/issues' }))
      yield* Effect.flip(api.request({ query: 'mutation { issueUpdate(id: "x", input: {}) { success } }' }))
      assert.lengthOf(sent, 2)
    }),
  )
  it.effect('classifies GraphQL sign-in failures so a connection can renew its credential', () =>
    Effect.gen(function* () {
      const { fetch } = stubFetch([
        [
          'POST',
          'https://api.linear.app/graphql',
          { json: { errors: [{ message: 'Sign in again', extensions: { code: 'UNAUTHENTICATED' } }] } },
        ],
      ])
      const api = makeServiceApi('linear', {
        fetch,
        apiUrl: 'https://api.linear.app',
        webUrl: 'https://linear.app',
        credential: Effect.succeed({ kind: 'key', token: 't' }),
      })
      assert.strictEqual((yield* Effect.flip(api.request({ query: 'query { viewer { id } }' }))).reason, 'unauthorized')
    }),
  )

  it.effect('refuses a call that isn’t one its service takes, and says which rule it breaks', () =>
    Effect.gen(function* () {
      const github = 'https://api.github.com'
      const query = 'query { viewer { id } }'
      const refused = [
        ['github', 'http://api.github.com', { path: '/user' }, 'must use HTTPS'],
        ['jira_cloud', 'https://jira.test/rest/api/3', { query, namespace: 'agile' }, 'does not take a Jira API namespace'],
        ['github', github, { query, path: '/user' }, 'without path, body or another method'],
        ['github', github, { query, body: {} }, 'without path, body or another method'],
        ['github', github, { query, method: 'GET' }, 'without path, body or another method'],
        ['trello', 'https://api.trello.com/1', { query }, 'has no GraphQL API'],
        ['linear', 'https://api.linear.app', { path: '/issues' }, 'take a GraphQL query or mutation'],
        ['github', github, {}, 'starting with one slash'],
        ['github', github, { path: '/issues', method: 'TRACE' }, 'Unsupported API method'],
        ['github', github, { path: '/issues', body: { a: 1 } }, 'takes no request body'],
        ['github', github, { path: '/graphql', method: 'POST' }, 'must use query'],
        ['github', github, { path: '/repos/a/b?x=1', method: 'PATCH' }, 'outside the fallback'],
      ] as const
      for (const [product, root, request, why] of refused) {
        const error = yield* Effect.flip(prepareApi(product, root, request))
        assert.strictEqual(error.reason, 'rejected')
        assert.include(error.message, why)
      }
      // This computer's own server is called without TLS, and a query says it is a POST where it says anything.
      for (const host of ['localhost', '127.0.0.1'])
        assert.strictEqual((yield* prepareApi('gitlab', `http://${host}:8080/api/v4`, { path: '/user' })).write, false)
      assert.isFalse((yield* prepareApi('github', github, { query, method: 'POST' })).write)
    }),
  )
  it.effect('says a GraphQL answer it can’t read, or one with no data, is no answer', () =>
    Effect.gen(function* () {
      for (const answer of [[1], {}, { data: null }, { data: 'done' }]) {
        const { fetch } = stubFetch([['POST', 'https://api.linear.app/graphql', { json: answer }]])
        const api = makeServiceApi('linear', {
          fetch,
          apiUrl: 'https://api.linear.app',
          webUrl: 'https://linear.app',
          credential: Effect.succeed({ kind: 'key', token: 't' }),
        })
        const error = yield* Effect.flip(api.request({ query: 'query { viewer { id } }' }))
        assert.strictEqual(error.reason, 'invalid_response')
        assert.include(error.message, Array.isArray(answer) ? 'did not return GraphQL' : 'returned no data')
      }
    }),
  )
})
