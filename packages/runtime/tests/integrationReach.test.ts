import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type Fetch, type Product, products } from '@althar/connectors'
import { type FakeService, type FakeServiceOptions, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Schema } from 'effect'

import { Connectors } from '../src/Config'
import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { Projects } from '../src/Projects'
import * as Runtime from '../src/Runtime'
import { agentFolderOf } from '../src/sentFiles'
import type { ToolAccess } from '../src/ToolServer'
import { callTool, repository, runtime, turnsFor } from './support'

/*
 * The lead's and coordinator's integration tools on the hosts and trackers
 * besides GitHub and Linear: GitLab, both Bitbucket products, Jira, Trello
 * and ClickUp. Each is one fake service whose API calls go to a stand-in
 * `fetch`, so a test sees exactly what each tool asks of its product's API:
 * the path each host keeps a pull request at, how each adds to its reviewers
 * or resolves a thread or puts a pull request back in draft, where each
 * tracker keeps an issue's attachments, and the account each reads to make
 * sure the connection still answers before a write. What a host can't do
 * (global search, team reviewers, drafts on an old version, reviews) is
 * refused before anything is sent for it.
 */

interface Call {
  readonly url: string
  readonly method: string
  readonly body: unknown
}
const Body = Schema.fromJsonString(Schema.Unknown)

const ROOTS: Partial<Record<Product, string>> = {
  gitlab: 'https://gitlab.com/api/v4',
  bitbucket_cloud: 'https://api.bitbucket.org/2.0',
  bitbucket_dc: 'https://bb.test/rest/api/latest',
  jira_cloud: 'https://jira.test/team/rest/api/3',
  trello: 'https://api.trello.com/1',
  clickup: 'https://api.clickup.com/api/v2',
}
const WEB: Partial<Record<Product, string>> = {
  bitbucket_dc: 'https://bb.test',
  jira_cloud: 'https://jira.test/team',
}

const setup = (
  product: Product,
  answer: (call: Call) => unknown = () => ({ id: 'saved' }),
  more: { readonly service?: FakeServiceOptions; readonly drafts?: boolean } = {},
) => {
  const fake = makeFakeService({ product, ...more.service })
  const service: FakeService = more.drafts === false ? { ...fake, capabilities: { ...fake.capabilities, drafts: false } } : fake
  const root = ROOTS[product] ?? ''
  const sent: Array<Call> = []
  const fetch: Fetch = async (url, init = {}) => {
    const call = {
      url,
      method: init.method ?? 'GET',
      body: typeof init.body === 'string' ? Schema.decodeUnknownSync(Body)(init.body) : null,
    }
    sent.push(call)
    const got = answer(call)
    return got instanceof Response ? got : new Response(JSON.stringify(got))
  }
  const host = ['gitlab', 'bitbucket_cloud', 'bitbucket_dc'].includes(product)
  const connectors = Layer.succeed(
    Connectors,
    Connectors.of({
      products: [
        {
          ...products[product],
          apiFor: () => root,
          apiAt: () => Effect.succeed(root),
          access: null,
          make: () => ({
            ...(product === 'bitbucket_cloud' || product === 'bitbucket_dc' ? {} : { tracker: service }),
            ...(host ? { host: service } : {}),
          }),
        },
      ],
      fetch,
      clientIds: {},
      callbackPort: 0,
      cliToken: () => Effect.succeed(null),
    }),
  )
  const open = Effect.gen(function* () {
    const instance = yield* Instance
    const web = WEB[product]
    yield* (yield* Connections).connectToken({
      product,
      token: 'test-token',
      user: 'you@example.com',
      key: 'a'.repeat(32),
      ...(web === undefined ? {} : { webUrl: web }),
      actorId: instance.personId,
    })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const threadId = yield* (yield* Coordinator).thread(project.projectId)
    const access: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, taskId: null, sessionId: 'none' }
    return yield* turnsFor(access)
  })
  const writes = () => sent.filter((one) => one.method !== 'GET')
  return { service, sent, writes, open, layer: runtime(':memory:', {}, { connectors }) }
}

describe('pull request tools on GitLab and Bitbucket', () => {
  it.live('searches GitLab’s merge requests a page at a time, following its link or a full page', () => {
    const h = setup('gitlab', (call) =>
      call.url.includes('page=1&')
        ? new Response(JSON.stringify([{ iid: 1 }]), {
            headers: { link: '<https://gitlab.com/api/v4/merge_requests?page=2>; rel="next"' },
          })
        : [{ iid: 2 }],
    )
    return Effect.gen(function* () {
      const { access } = yield* h.open
      // The host says there is a next page.
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retries', limit: 5 }), '"next_page":2')
      // A full page may have more after it; a short one is the last.
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retries', page: 2, limit: 1 }), '"next_page":3')
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retries', page: 3, limit: 5 }), '"next_page":null')
      assert.include(h.sent[0]?.url ?? '', '/merge_requests?scope=all&state=all&search=retries')
      // A connection named that isn't one is refused before anything is asked.
      const before = h.sent.length
      assert.match(yield* callTool(access, 'search_pull_requests', { query: 'retries', connection: 'nowhere' }), /Name one connected host/)
      assert.lengthOf(h.sent, before)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('adds GitLab reviewers by ID, resolves its discussions and marks a merge request draft by its title', () => {
    const h = setup('gitlab', (call) => (call.method === 'GET' ? { reviewers: [{ id: 3 }] } : { id: 1 }))
    h.service.addRepository(['meridian', 'api'])
    const pull = h.service.addPullRequest({ path: ['meridian', 'api'], title: 'Fix retries', author: 'colleague' })
    const titled = h.service.addPullRequest({ path: ['meridian', 'api'], title: 'Draft: Tidy', author: 'colleague' })
    const link = (number: number) => `https://gitlab.com/meridian/api/-/merge_requests/${number}`
    return Effect.gen(function* () {
      const { access, turn } = yield* h.open
      const message = yield* turn('Ask user 7 to review it, resolve the discussion, and put both back in draft')
      // Teams are GitHub's: nothing is sent for them.
      assert.match(
        yield* callTool(access, 'request_pull_request_reviewers', { pull_request: link(pull.number), teams: ['core'], message }),
        /Team review requests/,
      )
      assert.lengthOf(h.writes(), 0)
      yield* callTool(access, 'request_pull_request_reviewers', { pull_request: link(pull.number), reviewers: ['7'], message })
      assert.deepStrictEqual(h.writes()[0]?.body, { reviewer_ids: [3, 7] })
      assert.match(h.writes()[0]?.url ?? '', new RegExp(`/api/v4/projects/[^/]+/merge_requests/${pull.number}$`))
      yield* callTool(access, 'resolve_review_thread', { pull_request: link(pull.number), thread: 'd1', message })
      assert.strictEqual(h.writes()[1]?.method, 'PUT')
      assert.include(h.writes()[1]?.url ?? '', `/merge_requests/${pull.number}/discussions/d1`)
      assert.deepStrictEqual(h.writes()[1]?.body, { resolved: true })
      // GitLab's draft is in its title: added once, never twice.
      yield* callTool(access, 'mark_pull_request_draft', { pull_request: link(pull.number), message })
      yield* callTool(access, 'mark_pull_request_draft', { pull_request: link(titled.number), message })
      assert.deepStrictEqual(
        h
          .writes()
          .slice(2)
          .map((one) => one.body),
        [{ title: 'Draft: Fix retries' }, { title: 'Draft: Tidy' }],
      )
    }).pipe(Effect.provide(h.layer))
  })

  it.live('on Bitbucket Cloud, resolves a comment, marks a draft and adds a reviewer, but has no global search', () => {
    const h = setup('bitbucket_cloud', (call) => (call.method === 'GET' ? { reviewers: [{ uuid: '{ada}' }] } : { id: 1 }))
    h.service.addRepository(['meridian', 'api'])
    const pull = h.service.addPullRequest({ path: ['meridian', 'api'], title: 'Fix retries', author: 'colleague' })
    const link = `https://bitbucket.org/meridian/api/pull-requests/${pull.number}`
    const base = `https://api.bitbucket.org/2.0/repositories/meridian/api/pullrequests/${pull.number}`
    return Effect.gen(function* () {
      const { access, turn } = yield* h.open
      const message = yield* turn('Resolve it, put it in draft and ask Bea')
      assert.match(yield* callTool(access, 'search_pull_requests', { query: 'retries' }), /global search is available on GitHub/)
      yield* callTool(access, 'resolve_review_thread', { pull_request: link, thread: '42', message })
      yield* callTool(access, 'mark_pull_request_draft', { pull_request: link, message })
      yield* callTool(access, 'request_pull_request_reviewers', { pull_request: link, reviewers: ['{bea}'], message })
      assert.deepStrictEqual(
        h.writes().map((one) => [one.method, one.url, one.body]),
        [
          ['POST', `${base}/comments/42/resolve`, {}],
          ['PUT', base, { draft: true }],
          ['PUT', base, { reviewers: [{ uuid: '{ada}' }, { uuid: '{bea}' }] }],
        ],
      )
    }).pipe(Effect.provide(h.layer))
  })

  it.live('on Bitbucket Data Center, writes at the version it reads, at its projects’ and repositories’ path', () => {
    const h = setup('bitbucket_dc', (call) => (call.method === 'GET' ? { version: 5 } : { id: 1 }))
    h.service.addRepository(['MER', 'api'])
    const pull = h.service.addPullRequest({ path: ['MER', 'api'], title: 'Fix retries', author: 'colleague' })
    const link = `https://bb.test/projects/MER/repos/api/pull-requests/${pull.number}`
    const base = `https://bb.test/rest/api/latest/projects/MER/repos/api/pull-requests/${pull.number}`
    return Effect.gen(function* () {
      const { access, turn } = yield* h.open
      const message = yield* turn('Reopen that comment and put it in draft')
      yield* callTool(access, 'resolve_review_thread', { pull_request: link, thread: '9', resolved: false, message })
      yield* callTool(access, 'mark_pull_request_draft', { pull_request: link, message })
      assert.deepStrictEqual(
        h.writes().map((one) => [one.method, one.url, one.body]),
        [
          ['PUT', `${base}/comments/9`, { version: 5, state: 'OPEN' }],
          ['PUT', base, { version: 5, draft: true }],
        ],
      )
    }).pipe(Effect.provide(h.layer))
  })

  it.live('refuses a draft where the host’s version has none, and a review where its adapter posts none', () => {
    const h = setup('bitbucket_dc', () => ({ version: 1 }), { drafts: false, service: { reviews: false } })
    h.service.addRepository(['MER', 'api'])
    const pull = h.service.addPullRequest({ path: ['MER', 'api'], title: 'Fix retries', author: 'colleague', headSha: 'a'.repeat(40) })
    const link = `https://bb.test/projects/MER/repos/api/pull-requests/${pull.number}`
    return Effect.gen(function* () {
      const { access, turn } = yield* h.open
      const message = yield* turn('Put it in draft and approve it')
      assert.match(yield* callTool(access, 'mark_pull_request_draft', { pull_request: link, message }), /does not support drafts/)
      assert.match(
        yield* callTool(access, 'post_review', {
          pull_request: link,
          verdict: 'comment',
          body: 'Reviewed',
          commit: pull.headSha,
          message,
        }),
        /does not yet support posting reviews/,
      )
      assert.lengthOf(h.writes(), 0)
    }).pipe(Effect.provide(h.layer))
  })
})

describe('issue tools on Jira, Trello, ClickUp and GitLab', () => {
  const cases = [
    { product: 'jira_cloud' as const, ref: 'DEV-1', attachments: '/issue/DEV-1?fields=attachment', account: '/myself' },
    { product: 'trello' as const, ref: 'DEV-1', attachments: '/attachments', account: '/members/me' },
    { product: 'clickup' as const, ref: 'abc123', attachments: '/task/', account: '/user' },
    { product: 'gitlab' as const, ref: 'a/b#2', attachments: '/issues/2/discussions', account: '/user' },
  ]
  for (const one of cases)
    it.live(`reads ${one.product}’s attachments where it keeps them, and reads its account before editing a comment`, () => {
      const h = setup(one.product, (call) =>
        one.product === 'gitlab' && call.method === 'GET' && call.url.includes('/discussions')
          ? [{ id: 'discussion', individual_note: false, notes: [{ id: 42, body: 'See the log' }] }]
          : { id: 'saved', values: [] },
      )
      const issue = h.service.addIssue({
        ref: one.ref,
        title: 'Retry uploads',
        ...(one.product === 'gitlab' ? { with: { url: 'https://gitlab.com/a/b/-/issues/2' } } : {}),
      })
      return Effect.gen(function* () {
        const { access, turn } = yield* h.open
        const target = one.product === 'gitlab' ? issue.url : issue.ref
        const read = yield* callTool(access, 'read_issue_attachments', { issue: target })
        assert.isTrue(h.sent.some((call) => call.url.includes(one.attachments)))
        if (one.product === 'gitlab') assert.include(read, '"source":"comments"')
        const message = yield* turn('Correct that comment')
        const before = h.sent.length
        assert.include(yield* callTool(access, 'edit_issue_comment', { issue: target, comment: '42', body: 'Corrected', message }), 'saved')
        // The account it reads first, then the one edit.
        const after = h.sent.slice(before)
        assert.isTrue(after.some((call) => call.method === 'GET' && call.url.endsWith(one.account)))
        assert.lengthOf(
          after.filter((call) => call.method !== 'GET'),
          1,
        )
      }).pipe(Effect.provide(h.layer))
    })

  it.live('uploads a file by its path in the working folder, and refuses a folder, a file too big and one not there', () => {
    const h = setup('trello', () => [{ id: 'file', filename: 'report.txt' }])
    const issue = h.service.addIssue({ ref: 'DEV-1', title: 'Retry uploads' })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.open
      const { folder } = yield* agentFolderOf(access.threadId)
      assert.isNotNull(folder)
      if (folder === null) return
      mkdirSync(join(folder, 'logs'), { recursive: true })
      writeFileSync(join(folder, 'report.txt'), 'Report')
      writeFileSync(join(folder, 'big.bin'), Buffer.alloc(5 * 1024 * 1024 + 1))
      const message = yield* turn('Attach the report')
      assert.match(yield* callTool(access, 'upload_issue_attachment', { issue: issue.ref, path: 'logs', message }), /regular file/)
      assert.match(yield* callTool(access, 'upload_issue_attachment', { issue: issue.ref, path: 'big.bin', message }), /at most 5 MiB/)
      assert.match(
        yield* callTool(access, 'upload_issue_attachment', { issue: issue.ref, path: 'missing.txt', message }),
        /ENOENT|no such/i,
      )
      assert.lengthOf(h.writes(), 0)
      assert.include(yield* callTool(access, 'upload_issue_attachment', { issue: issue.ref, path: 'report.txt', message }), 'report.txt')
      assert.lengthOf(h.writes(), 1)
    }).pipe(Effect.provide(h.layer))
  })
})
