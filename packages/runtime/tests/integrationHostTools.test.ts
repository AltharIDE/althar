import { type Fetch, makeServiceApi, type Product, products } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { makeFakeService } from '@althar/connectors/testing'
import { Effect, Layer } from 'effect'

import { Connectors } from '../src/Config'
import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { Projects } from '../src/Projects'
import * as Runtime from '../src/Runtime'
import { callTool, hosted, repository, runtime, turnsFor } from './support'

import { bitbucketThreadRequest, reviewerRequest } from '../src/integrationHostTools'

describe('adding pull request reviewers', () => {
  it.effect('resolves and reopens Bitbucket conversations without changing their text', () =>
    Effect.gen(function* () {
      const api = makeServiceApi('bitbucket_dc', {
        apiUrl: 'https://host.test/rest/api/latest',
        webUrl: 'https://host.test',
        credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
        fetch: async () => new Response(JSON.stringify({ version: 4, text: 'Original comment' })),
      })
      assert.deepStrictEqual(yield* bitbucketThreadRequest('bitbucket_dc', api, '/pulls/1', '42', true), {
        method: 'PUT',
        path: '/pulls/1/comments/42',
        body: { version: 4, state: 'RESOLVED' },
      })
      assert.deepStrictEqual(yield* bitbucketThreadRequest('bitbucket_cloud', api, '/pulls/1', '42', false), {
        method: 'DELETE',
        path: '/pulls/1/comments/42/resolve',
        body: {},
      })
    }),
  )
  it.effect('asks GitHub for reviewers and teams at once, and refuses what a host can’t take', () =>
    Effect.gen(function* () {
      const api = makeServiceApi('github', {
        apiUrl: 'https://api.github.test',
        webUrl: 'https://github.test',
        credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
        fetch: async () => new Response(JSON.stringify({ version: 2 })),
      })
      assert.deepStrictEqual(yield* reviewerRequest('github', api, '/pulls/1', ['ada'], ['core']), {
        method: 'POST',
        path: '/pulls/1/requested_reviewers',
        body: { reviewers: ['ada'], team_reviewers: ['core'] },
      })
      // GitLab takes user ids, not names, and GitHub's threads have no resolution this asks for.
      assert.isDefined(yield* Effect.flip(reviewerRequest('gitlab', api, '/pulls/1', ['ada'], [])))
      assert.isDefined(yield* Effect.flip(bitbucketThreadRequest('github', api, '/pulls/1', '42', true)))
      assert.deepStrictEqual(yield* bitbucketThreadRequest('bitbucket_cloud', api, '/pulls/1', '42', true), {
        method: 'POST',
        path: '/pulls/1/comments/42/resolve',
        body: {},
      })
      assert.deepStrictEqual(yield* bitbucketThreadRequest('bitbucket_dc', api, '/pulls/1', '42', false), {
        method: 'PUT',
        path: '/pulls/1/comments/42',
        body: { version: 2, state: 'OPEN' },
      })
    }),
  )
  for (const fixture of [
    {
      product: 'gitlab' as const,
      current: { reviewers: [{ id: 12 }, { id: 21 }] },
      asked: ['21', '34'],
      expected: { reviewer_ids: [12, 21, 34] },
    },
    {
      product: 'bitbucket_cloud' as const,
      current: { reviewers: [{ uuid: '{ada}' }, { uuid: '{bea}' }] },
      asked: ['{bea}', '{cy}'],
      expected: { reviewers: [{ uuid: '{ada}' }, { uuid: '{bea}' }, { uuid: '{cy}' }] },
    },
    {
      product: 'bitbucket_dc' as const,
      current: { version: 7, reviewers: [{ user: { name: 'ada' } }, { user: { name: 'bea' } }] },
      asked: ['bea', 'cy'],
      expected: { version: 7, reviewers: [{ user: { name: 'ada' } }, { user: { name: 'bea' } }, { user: { name: 'cy' } }] },
    },
  ])
    it.effect(`preserves existing reviewers and deduplicates additions on ${fixture.product}`, () =>
      Effect.gen(function* () {
        const api = makeServiceApi(fixture.product, {
          apiUrl: 'https://host.test/api',
          webUrl: 'https://host.test',
          credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
          fetch: async () => new Response(JSON.stringify(fixture.current)),
        })
        const request = yield* reviewerRequest(fixture.product, api, '/pulls/1', fixture.asked, [])
        assert.strictEqual(request.method, 'PUT')
        assert.deepStrictEqual(request.body, fixture.expected)
      }),
    )
})

const path = ['meridian', 'api']

const hostTools = (
  product: Extract<Product, 'github' | 'gitlab' | 'bitbucket_cloud' | 'bitbucket_dc'>,
  options: {
    readonly webUrl: string
    readonly fetch?: Fetch
    readonly drafts?: boolean
    readonly reviews?: boolean
    readonly working?: string
  },
) => {
  const service = makeFakeService({ product, ...(options.reviews === undefined ? {} : { reviews: options.reviews }) })
  const host = { ...service, capabilities: { ...service.capabilities, drafts: options.drafts ?? true } }
  service.addRepository(path)
  const connector = { ...products[product], make: () => ({ host }), access: service.access }
  const layer = runtime(
    ':memory:',
    {},
    {
      connectors: Layer.succeed(
        Connectors,
        Connectors.of({
          products: [connector],
          fetch: options.fetch ?? (() => Promise.reject(new Error('No request expected'))),
          clientIds: {},
          callbackPort: 0,
          cliToken: () => Effect.succeed(null),
        }),
      ),
    },
  )
  const open = Effect.gen(function* () {
    const { projectId } = yield* (yield* Projects).open({
      envelope: yield* Runtime.envelope('project.open', {}),
      path: options.working ?? repository(),
    })
    const connections = yield* Connections
    const { personId } = yield* Instance
    const connect = connections.connectToken({ product, webUrl: options.webUrl, token: 'test-token', actorId: personId })
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const tools = yield* turnsFor({ role: 'coordinator', projectId, threadId, taskId: null, sessionId: 'none' })
    return { ...tools, connect }
  })
  return { service, layer, open }
}

describe('pull request tools across code hosts', () => {
  it.live('asks for a connected account before searching or acting on a pull request', () => {
    const h = hostTools('github', { webUrl: 'https://github.com' })
    const pull = h.service.addPullRequest({ path, title: 'Retry', author: 'ada' })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.open
      const message = yield* turn('Ask Bea to review and open the change as a draft')
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retry' }), 'Name one connected host')
      assert.include(
        yield* callTool(access, 'request_pull_request_reviewers', {
          pull_request: pull.url,
          reviewers: ['bea'],
          message,
        }),
        'pull request link on a connected host',
      )
      assert.lengthOf(h.service.reviewsPosted, 0)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('accepts a pull request number in its project and can request only a GitHub team', () => {
    const pathSent: Array<string> = []
    const working = hosted(path).working
    const h = hostTools('github', {
      webUrl: 'https://github.test',
      working,
      fetch: async (url) => {
        pathSent.push(new URL(url).pathname)
        return Response.json({ team_reviewers: ['core'] })
      },
    })
    // The project binding uses github.test, and a number resolves through the host to its browser URL.
    const pull = h.service.addPullRequest({ path, title: 'Retry', author: 'ada' })
    return Effect.gen(function* () {
      const { access, turn, connect } = yield* h.open
      yield* connect
      const { personId } = yield* Instance
      yield* (yield* Connections).connectToken({
        product: 'github',
        webUrl: 'https://github.com',
        token: 'public-test-token',
        actorId: personId,
      })
      assert.include(yield* callTool(access, 'search_pull_requests', { connection: 'github', query: 'retry' }), 'Name one connected host')
      const message = yield* turn('Request the Core team on this pull request')
      assert.include(
        yield* callTool(access, 'request_pull_request_reviewers', {
          pull_request: pull.number,
          teams: ['core'],
          message,
        }),
        '"core"',
      )
      assert.isTrue(pathSent.some((one) => one.endsWith(`/pulls/${pull.number}/requested_reviewers`)))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('pages GitLab search, keeps reviewer requests individual, and reopens its discussion', () => {
    const requests: Array<{ path: string; method: string; body: string }> = []
    const h = hostTools('gitlab', {
      webUrl: 'https://gitlab.com',
      reviews: false,
      fetch: async (url, init) => {
        const parsed = new URL(url)
        const body = typeof init?.body === 'string' ? init.body : ''
        requests.push({ path: parsed.pathname, method: init?.method ?? 'GET', body })
        if (parsed.pathname.endsWith('/merge_requests')) {
          const page = parsed.searchParams.get('page')
          return Response.json(
            page === '3' ? [] : [{ iid: 14 }],
            page === '1'
              ? {
                  headers: { Link: `<${parsed.href.replace('page=1', 'page=2')}>; rel="next"` },
                }
              : undefined,
          )
        }
        if (body.includes('resolved')) return Response.json({ resolved: false })
        if (init?.method === 'PUT') return Response.json({ title: 'Draft: Retry' })
        return Response.json({ reviewers: [{ id: 12 }] })
      },
    })
    const pull = h.service.addPullRequest({ path, title: 'Retry', author: 'ada', headSha: 'a'.repeat(40) })
    const other = h.service.addPullRequest({ path, title: 'draft: Another retry', author: 'ada' })
    const link = (number: number) => `https://gitlab.com/meridian/api/-/merge_requests/${number}`
    return Effect.gen(function* () {
      const { access, turn, connect } = yield* h.open
      yield* connect
      assert.deepStrictEqual(JSON.parse(yield* callTool(access, 'search_pull_requests', { query: 'retry', limit: 2 })), {
        items: [{ iid: 14 }],
        next_page: 2,
      })
      assert.deepStrictEqual(JSON.parse(yield* callTool(access, 'search_pull_requests', { query: 'retry', page: 2, limit: 1 })), {
        items: [{ iid: 14 }],
        next_page: 3,
      })
      assert.deepStrictEqual(JSON.parse(yield* callTool(access, 'search_pull_requests', { query: 'retry', page: 3, limit: 1 })), {
        items: [],
        next_page: null,
      })
      const message = yield* turn('Ask reviewer 34, reopen the discussion, and move the change to draft')
      assert.include(
        yield* callTool(access, 'request_pull_request_reviewers', {
          pull_request: link(pull.number),
          teams: ['core'],
          message,
        }),
        'supported on GitHub',
      )
      assert.include(
        yield* callTool(access, 'post_review', {
          pull_request: link(pull.number),
          verdict: 'comment',
          body: 'Reviewed',
          commit: pull.headSha,
          message,
        }),
        'does not yet support posting reviews',
      )
      assert.include(
        yield* callTool(access, 'request_pull_request_reviewers', {
          pull_request: link(pull.number),
          reviewers: ['34'],
          message,
        }),
        'Draft: Retry',
      )
      assert.include(
        yield* callTool(access, 'resolve_review_thread', {
          pull_request: link(pull.number),
          thread: 'thread/1',
          resolved: false,
          message,
        }),
        '"resolved":false',
      )
      assert.include(yield* callTool(access, 'mark_pull_request_draft', { pull_request: link(pull.number), message }), 'Draft: Retry')
      yield* callTool(access, 'mark_pull_request_draft', { pull_request: link(other.number), message })
      assert.deepStrictEqual(
        requests.filter((one) => one.method === 'PUT').map(({ path, body }) => [path.split('/merge_requests')[1], JSON.parse(body)]),
        [
          [`/${pull.number}`, { reviewer_ids: [12, 34] }],
          [`/${pull.number}/discussions/thread%2F1`, { resolved: false }],
          [`/${pull.number}`, { title: 'Draft: Retry' }],
          [`/${other.number}`, { title: 'draft: Another retry' }],
        ],
      )
    }).pipe(Effect.provide(h.layer))
  })

  for (const fixture of [
    {
      product: 'bitbucket_cloud',
      webUrl: 'https://bitbucket.org',
      link: (number: number) => `https://bitbucket.org/meridian/api/pull-requests/${number}`,
      base: '/repositories/meridian/api/pullrequests/',
      comment: '/comments/42/resolve',
      method: 'POST',
      body: {},
    },
    {
      product: 'bitbucket_dc',
      webUrl: 'https://bitbucket.test',
      link: (number: number) => `https://bitbucket.test/projects/meridian/repos/api/pull-requests/${number}/overview`,
      base: '/projects/meridian/repos/api/pull-requests/',
      comment: '/comments/42',
      method: 'PUT',
      body: { version: 7, state: 'RESOLVED' },
    },
  ] as const)
    it.live(`resolves a comment on ${fixture.product} and explains unavailable search and drafts`, () => {
      const sent: Array<{ url: string; method: string; body: string }> = []
      const h = hostTools(fixture.product, {
        webUrl: fixture.webUrl,
        drafts: fixture.product === 'bitbucket_cloud',
        fetch: async (url, init) => {
          sent.push({ url: new URL(url).pathname, method: init?.method ?? 'GET', body: typeof init?.body === 'string' ? init.body : '' })
          return Response.json({ version: 7, resolved: true })
        },
      })
      const pull = h.service.addPullRequest({ path, title: 'Retry', author: 'ada' })
      return Effect.gen(function* () {
        const { access, turn, connect } = yield* h.open
        yield* connect
        const message = yield* turn('Resolve comment 42 on the retry change')
        const pull_request = fixture.link(pull.number)
        assert.include(
          yield* callTool(access, 'search_pull_requests', { query: 'retry' }),
          'global search is available on GitHub and GitLab',
        )
        if (fixture.product === 'bitbucket_dc')
          assert.include(yield* callTool(access, 'mark_pull_request_draft', { pull_request, message }), 'does not support drafts')
        assert.include(yield* callTool(access, 'resolve_review_thread', { pull_request, thread: '42', message }), '"resolved":true')
        const writes = sent.filter((one) => one.method !== 'GET')
        assert.lengthOf(writes, 1)
        assert.strictEqual(writes[0]?.method, fixture.method)
        assert.isTrue(writes[0]?.url.endsWith(`${fixture.base}${pull.number}${fixture.comment}`))
        assert.deepStrictEqual(JSON.parse(writes[0]?.body ?? ''), fixture.body)
        if (fixture.product === 'bitbucket_cloud') {
          const draftMessage = yield* turn('Return the retry change to draft')
          assert.include(yield* callTool(access, 'mark_pull_request_draft', { pull_request, message: draftMessage }), '"resolved":true')
          assert.deepStrictEqual(sent.at(-1), {
            url: `/2.0${fixture.base}${pull.number}`,
            method: 'PUT',
            body: '{"draft":true}',
          })
        }
      }).pipe(Effect.provide(h.layer))
    })
})
