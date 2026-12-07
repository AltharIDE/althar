import { type Fetch, type Product, products } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { makeFakeService } from '@althar/connectors/testing'
import { Effect, Layer, Logger } from 'effect'

import { Connectors } from '../../../src/store/instance/config'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { callTool, hosted, repository, runtime, turnsFor } from '../../support/support'

// What each host's calls build is tested with its adapter (packages/connectors/tests/model/hosting.test.ts); here, the tools that send them.

const path = ['meridian', 'api']

/** The tools' failures the runtime logged: a refusal of Althar's own is said to the agent, and logs nothing. */
const failures = () => {
  const lines: Array<string> = []
  const logger = Logger.make((options) => {
    const said = String(Array.isArray(options.message) ? options.message[0] : options.message)
    if (said.startsWith("Althar's tool ")) lines.push(said)
  })
  return { lines, layer: Logger.layer([logger]) }
}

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

  it.live('refuses as Althar what a host can’t take, in Althar’s own words, without asking the host for it', () => {
    const sent: Array<string> = []
    const github = hostTools('github', {
      webUrl: 'https://github.com',
      fetch: async (url, init) => {
        sent.push(`${init?.method ?? 'GET'} ${new URL(url).pathname}`)
        // The thread is another pull request's.
        return Response.json({ data: { node: { pullRequest: { url: 'https://github.com/meridian/api/pull/999' } } } })
      },
    })
    const pull = github.service.addPullRequest({ path, title: 'Retry', author: 'ada' })
    const logged = failures()
    return Effect.gen(function* () {
      const { access, turn, connect } = yield* github.open
      yield* connect
      assert.strictEqual(
        yield* callTool(access, 'search_pull_requests', { query: 'retry', page: 11, limit: 100 }),
        'GitHub Search returns at most 1000 matches per query. Split by created or updated dates and search each range.',
      )
      assert.lengthOf(sent, 0)
      const message = yield* turn('Resolve that thread')
      assert.strictEqual(
        yield* callTool(access, 'resolve_review_thread', { pull_request: pull.url, thread: 'PRRT_1', message }),
        'That review thread belongs to another pull request.',
      )
      // Only the read of whose thread it is went: nothing was resolved.
      assert.deepStrictEqual(sent, ['POST /graphql'])
      assert.deepStrictEqual(logged.lines, [])
    }).pipe(Effect.provide(github.layer), Effect.provide(logged.layer))
  })

  it.live('refuses a GitLab reviewer by name in Althar’s own words, without asking GitLab', () => {
    const sent: Array<string> = []
    const h = hostTools('gitlab', {
      webUrl: 'https://gitlab.com',
      fetch: async (url, init) => {
        sent.push(`${init?.method ?? 'GET'} ${new URL(url).pathname}`)
        return Response.json({ reviewers: [] })
      },
    })
    const pull = h.service.addPullRequest({ path, title: 'Retry', author: 'ada' })
    const logged = failures()
    return Effect.gen(function* () {
      const { access, turn, connect } = yield* h.open
      yield* connect
      const message = yield* turn('Ask Bea to review')
      assert.strictEqual(
        yield* callTool(access, 'request_pull_request_reviewers', {
          pull_request: `https://gitlab.com/meridian/api/-/merge_requests/${pull.number}`,
          reviewers: ['bea'],
          message,
        }),
        'GitLab reviewers are numeric user IDs; read /users with code_host_api to resolve names.',
      )
      assert.lengthOf(sent, 0)
      assert.deepStrictEqual(logged.lines, [])
    }).pipe(Effect.provide(h.layer), Effect.provide(logged.layer))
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
