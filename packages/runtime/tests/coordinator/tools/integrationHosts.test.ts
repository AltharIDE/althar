import type { Fetch, Product } from '@althar/connectors'
import { makeFakeService, type FakeService } from '@althar/connectors/testing'
import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { timestamp } from '../../../src/store/records/records'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, repository, runtime, turnsFor } from '../../support/support'

/*
 * The integration tools on each code host, through the tool server: what each
 * sends the host, and what it refuses before anything is sent.
 */

type Host = 'github' | 'gitlab' | 'bitbucket_cloud' | 'bitbucket_dc'

interface Call {
  readonly url: string
  readonly method: string
  readonly body: Readonly<Record<string, unknown>>
}

/** A pull request's link as each host writes one. */
const linkOn = (product: Host, number: number) =>
  ({
    github: `https://github.com/meridian/api/pull/${number}`,
    gitlab: `https://gitlab.com/meridian/api/-/merge_requests/${number}`,
    bitbucket_cloud: `https://bitbucket.org/meridian/api/pull-requests/${number}`,
    bitbucket_dc: `https://bitbucket.meridian.test/projects/meridian/repos/api/pull-requests/${number}`,
  })[product]

/** A project on one connected host, with a colleague's open pull request there; `answer` is what the host's API says. */
const on = (product: Host, answer: (call: Call) => unknown = () => ({}), options: { readonly reviews?: boolean } = {}) => {
  const host: FakeService = makeFakeService({ product, ...options })
  host.addRepository(['meridian', 'api'])
  const pull = host.addPullRequest({ path: ['meridian', 'api'], title: 'Fix retries', author: 'colleague', headSha: 'a'.repeat(40) })
  const sent: Array<Call> = []
  const fetch: Fetch = async (url, init = {}) => {
    const body =
      typeof init.body === 'string'
        ? Schema.decodeUnknownSync(Schema.fromJsonString(Schema.Record(Schema.String, Schema.Unknown)))(init.body)
        : {}
    const call = { url, method: init.method ?? 'GET', body }
    sent.push(call)
    return new Response(JSON.stringify(answer(call)), { status: 200 })
  }
  const layer = runtime(':memory:', {}, { connectors: fakeConnectors({ [product]: host }, { fetch }) })
  const session = Effect.gen(function* () {
    const instance = yield* Instance
    const web: Partial<Record<Product, string>> = {
      github: 'https://github.com',
      gitlab: 'https://gitlab.com',
      bitbucket_dc: 'https://bitbucket.meridian.test',
    }
    yield* (yield* Connections).connectToken({
      product,
      token: 'test-token',
      actorId: instance.personId,
      ...(web[product] === undefined ? {} : { webUrl: web[product] }),
      ...(product === 'bitbucket_cloud' ? { user: 'you@meridian.test' } : {}),
    })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const threadId = yield* (yield* Coordinator).thread(project.projectId)
    const access: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, taskId: null, sessionId: 'none' }
    return yield* turnsFor(access)
  })
  return { host, pull, link: linkOn(product, pull.number), sent, layer, session }
}

const writes = (sent: ReadonlyArray<Call>) => sent.filter((call) => call.method !== 'GET')

describe('searching pull requests', () => {
  it.live('pages GitLab’s merge requests while a page is full, and ends after a short one', () => {
    const h = on('gitlab', (call) => (call.url.includes('/merge_requests') ? [{ iid: 1 }, { iid: 2 }] : {}))
    return Effect.gen(function* () {
      const { access } = yield* h.session
      const full = yield* callTool(access, 'search_pull_requests', { query: 'retries', limit: 2 })
      assert.include(full, '"next_page":2')
      const short = yield* callTool(access, 'search_pull_requests', { query: 'retries', limit: 3, page: 2 })
      assert.include(short, '"next_page":null')
      assert.include(h.sent.at(-1)?.url ?? '', 'search=retries&per_page=3&page=2')
    }).pipe(Effect.provide(h.layer))
  })

  it.live('says where a host has no search of its own, and refuses a page before the first', () => {
    const h = on('bitbucket_cloud')
    return Effect.gen(function* () {
      const { access } = yield* h.session
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retries' }), 'code_host_api')
      for (const page of [0, 1.5])
        assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retries', page }), 'positive integer')
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 7 }), 'do not match')
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'retries', connection: 'github' }), 'Name one connected host')
      assert.lengthOf(h.sent, 0)
    }).pipe(Effect.provide(h.layer))
  })
})

describe('requesting reviewers', () => {
  it.live('refuses a request naming nobody, a pull request no host answers for, and teams or names where a host takes neither', () => {
    const h = on('gitlab')
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Ask for a review')
      const ask = (input: Record<string, unknown>) =>
        callTool(access, 'request_pull_request_reviewers', { pull_request: h.link, message, ...input })
      assert.include(yield* ask({}), 'at least one reviewer')
      assert.include(yield* ask({ teams: ['core'] }), 'supported on GitHub')
      assert.include(yield* ask({ reviewers: ['ada'] }), 'numeric user IDs')
      assert.include(yield* ask({ pull_request: 'https://elsewhere.test/a/b/pull/1', reviewers: ['1'] }), 'connected host')
      assert.lengthOf(writes(h.sent), 0)
    }).pipe(Effect.provide(h.layer))
  })

  for (const [product, current, asked, expected] of [
    ['gitlab', { reviewers: [{ id: 12 }] }, '34', { reviewer_ids: [12, 34] }],
    ['bitbucket_cloud', { reviewers: [{ uuid: '{ada}' }] }, '{bea}', { reviewers: [{ uuid: '{ada}' }, { uuid: '{bea}' }] }],
    [
      'bitbucket_dc',
      { version: 3, reviewers: [{ user: { name: 'ada' } }] },
      'bea',
      { version: 3, reviewers: [{ user: { name: 'ada' } }, { user: { name: 'bea' } }] },
    ],
  ] as const)
    it.live(`sends ${product} its whole reviewer list on the person’s word`, () => {
      const h = on(product, (call) => (call.method === 'GET' ? current : {}))
      return Effect.gen(function* () {
        const { access, turn } = yield* h.session
        const message = yield* turn('Ask for a review')
        yield* callTool(access, 'request_pull_request_reviewers', { pull_request: h.link, reviewers: [asked], message })
        assert.deepStrictEqual(
          writes(h.sent).map((call) => [call.method, call.body]),
          [['PUT', expected]],
        )
      }).pipe(Effect.provide(h.layer))
    })
})

describe('resolving a review thread', () => {
  it.live('refuses without a thread, and one that is another pull request’s on GitHub', () => {
    let node: unknown = { pullRequest: { url: 'https://github.com/meridian/api/pull/99' } }
    const h = on('github', () => ({ data: { node } }))
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Resolve it')
      const resolve = (input: Record<string, unknown>) =>
        callTool(access, 'resolve_review_thread', { pull_request: h.link, message, ...input })
      assert.include(yield* resolve({}), 'Name the review thread')
      assert.include(yield* resolve({ thread: 't' }), 'another pull request')
      node = null
      assert.include(yield* resolve({ thread: 't' }), 'another pull request')
      assert.isFalse(h.sent.some((call) => String(call.body['query']).includes('mutation')))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('reopens a GitHub thread where asked to', () => {
    const h: ReturnType<typeof on> = on('github', (call) =>
      String(call.body['query']).includes('mutation')
        ? { data: { result: { thread: { id: 't', isResolved: false } } } }
        : { data: { node: { pullRequest: { url: h.pull.url } } } },
    )
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Reopen it')
      yield* callTool(access, 'resolve_review_thread', { pull_request: h.link, thread: 't', resolved: false, message })
      assert.isTrue(h.sent.some((call) => String(call.body['query']).includes('unresolveReviewThread')))
    }).pipe(Effect.provide(h.layer))
  })

  for (const [product, method, path] of [
    ['gitlab', 'PUT', '/discussions/t'],
    ['bitbucket_cloud', 'POST', '/comments/t/resolve'],
    ['bitbucket_dc', 'PUT', '/comments/t'],
  ] as const)
    it.live(`resolves a conversation as ${product} does`, () => {
      const h = on(product, (call) => (call.method === 'GET' ? { version: 2 } : {}))
      return Effect.gen(function* () {
        const { access, turn } = yield* h.session
        const message = yield* turn('Resolve it')
        yield* callTool(access, 'resolve_review_thread', { pull_request: h.link, thread: 't', message })
        const [write, ...more] = writes(h.sent)
        assert.deepStrictEqual([write?.method, write?.url.endsWith(path), more.length], [method, true, 0])
      }).pipe(Effect.provide(h.layer))
    })
})

describe('returning a pull request to draft', () => {
  for (const [product, expected] of [
    ['gitlab', { title: 'Draft: Fix retries' }],
    ['bitbucket_cloud', { draft: true }],
    ['bitbucket_dc', { version: 5, draft: true }],
  ] as const)
    it.live(`asks ${product} for a draft as it takes one`, () => {
      const h = on(product, (call) => (call.method === 'GET' ? { version: 5 } : {}))
      return Effect.gen(function* () {
        const { access, turn } = yield* h.session
        const message = yield* turn('Back to draft')
        yield* callTool(access, 'mark_pull_request_draft', { pull_request: h.link, message })
        assert.deepStrictEqual(
          writes(h.sent).map((call) => call.body),
          [expected],
        )
      }).pipe(Effect.provide(h.layer))
    })

  it.live('leaves a draft as it is, keeps a title that says so already, and refuses one no longer open', () => {
    const h = on('gitlab')
    const drafted = h.host.addPullRequest({
      path: ['meridian', 'api'],
      title: 'Draft: Later',
      author: 'colleague',
      headSha: 'b'.repeat(40),
      draft: true,
    })
    const closed = h.host.addPullRequest({
      path: ['meridian', 'api'],
      title: 'Done',
      author: 'colleague',
      headSha: 'c'.repeat(40),
      state: 'closed',
    })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Back to draft')
      assert.include(
        yield* callTool(access, 'mark_pull_request_draft', { pull_request: linkOn('gitlab', drafted.number), message }),
        'already a draft',
      )
      assert.include(
        yield* callTool(access, 'mark_pull_request_draft', { pull_request: linkOn('gitlab', closed.number), message }),
        'Only an open',
      )
      assert.lengthOf(writes(h.sent), 0)
    }).pipe(Effect.provide(h.layer))
  })
})

describe('posting a review', () => {
  const asked = (commit: string) => ({ verdict: 'comment', body: 'Read it', commit })

  it.live('refuses a new review missing a part, with a line that isn’t one, or of the person’s own pull request', () => {
    const h = on('github')
    const own = h.host.addPullRequest({ path: ['meridian', 'api'], title: 'Mine', author: 'you', headSha: 'd'.repeat(40) })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Review it')
      const post = (input: Record<string, unknown>) => callTool(access, 'post_review', { message, ...input })
      for (const input of [
        {},
        { pull_request: h.pull.url },
        { pull_request: h.pull.url, verdict: 'comment' },
        { pull_request: h.pull.url, verdict: 'comment', body: 'Read it' },
      ])
        assert.include(yield* post(input), 'Give a draft ID')
      assert.include(
        yield* post({ pull_request: h.pull.url, ...asked(h.pull.headSha ?? ''), comments: [{ path: 'a.ts', line: 0, body: 'Here' }] }),
        'positive integers',
      )
      assert.include(yield* post({ pull_request: own.url, ...asked(own.headSha ?? ''), verdict: 'approve' }), 'cannot approve')
      assert.lengthOf(h.host.reviewsPosted, 0)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('posts what the agent wrote without its credit lines or what looks like a credential', () => {
    const h = on('github')
    const signed = 'Authorization: Basic made-up-for-a-test\n\nCo-Authored-By: Claude <noreply@anthropic.com>'
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      yield* callTool(access, 'post_review', {
        pull_request: h.pull.url,
        ...asked(h.pull.headSha ?? ''),
        body: `Reviewed: ${signed}`,
        comments: [{ path: 'a.ts', line: 1, body: `Here: ${signed}` }],
        message: yield* turn('Review it'),
      })
      const posted = h.host.reviewsPosted[0]?.review
      assert.match(posted?.body ?? '', /^Reviewed: Authorization: Basic \[REDACTED\]\n\n<sub>From Althar/)
      assert.deepStrictEqual(posted?.comments, [{ path: 'a.ts', line: 1, body: 'Here: Authorization: Basic [REDACTED]' }])
    }).pipe(Effect.provide(h.layer))
  })

  it.live('refuses on a host whose adapter posts none', () => {
    const h = on('github', undefined, { reviews: false })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Review it')
      assert.include(
        yield* callTool(access, 'post_review', { pull_request: h.pull.url, ...asked(h.pull.headSha ?? ''), message }),
        'does not yet support',
      )
    }).pipe(Effect.provide(h.layer))
  })

  /** A saved review card for the pull request, as drafting one leaves it. */
  const card = (h: ReturnType<typeof on>, projectId: string, url = h.pull.url, head = h.pull.headSha) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const [connection] = yield* (yield* Connections).list
      const project = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Review retries',
        draft: true,
      })
      const id = yield* newId(Ids.reviewDraft)
      const at = yield* timestamp
      yield* sql`INSERT INTO review_drafts ${sql.insert({ id, projectId, taskId: project.taskId, threadId: project.threadId, connectionId: connection?.id ?? '', product: 'github', repository: 'meridian/api', number: h.pull.number, url, title: h.pull.title, author: 'colleague', outside: 0, headCommit: head ?? '', drafter: null, account: null, suggested: 'comment', verdict: null, summary: 'Reviewed', comments: '[]', state: 'pending', draftedByActorId: instance.systemId, createdAt: at, updatedAt: at })}`
      return { id, taskId: project.taskId }
    })

  it.live('posts a saved card only as it was saved, and only on the commit it read', () => {
    const h = on('github')
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const message = yield* turn('Post it')
      const post = (input: Record<string, unknown>) => callTool(access, 'post_review', { message, ...input })
      assert.include(yield* post({ draft: 'rev_none' }), 'No review draft')
      const saved = yield* card(h, access.projectId)
      // A waiting card is posted itself rather than leaving a second review beside it.
      assert.include(yield* post({ pull_request: h.pull.url, ...asked(h.pull.headSha ?? '') }), `has review draft ${saved.id}`)
      for (const changed of [{ body: 'Other' }, { commit: 'e'.repeat(40) }, { comments: [] }])
        assert.include(yield* post({ draft: saved.id, ...changed }), 'uses the saved card')
      h.host.pushByHand(h.pull.number)
      assert.include(yield* post({ draft: saved.id }), 'head moved')
      assert.lengthOf(h.host.reviewsPosted, 0)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('says a saved card that is posted already is, though posting changed what it says, and that a closed one wasn’t posted', () => {
    const h = on('github')
    const own = h.host.addPullRequest({ path: ['meridian', 'api'], title: 'Mine', author: 'you', headSha: 'd'.repeat(40) })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const sql = yield* SqlClient.SqlClient
      const saved = yield* card(h, access.projectId, own.url, own.headSha)
      yield* sql`UPDATE review_drafts SET author = 'you' WHERE id = ${saved.id}`
      const message = yield* turn('Post it')
      const post = (draft: string) => callTool(access, 'post_review', { draft, verdict: 'request_changes', message })
      // Its author's own verdict goes as a comment, whose words say so: what the card says now isn't what was asked for.
      const first = yield* post(saved.id)
      assert.include(first, '"state":"posted"')
      assert.include(first, 'posted as a comment')
      assert.strictEqual(yield* post(saved.id), first)
      assert.lengthOf(h.host.reviewsPosted, 1)
      // Discarded as it is asked for, nothing was sent, which is known.
      const other = yield* card(h, access.projectId)
      yield* sql`UPDATE review_drafts SET state = 'discarded' WHERE id = ${other.id}`
      assert.notInclude(yield* post(other.id), 'uncertain')
      assert.lengthOf(h.host.reviewsPosted, 1)
      const receipts = yield* sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE operation = 'post_review' ORDER BY rowid`
      assert.deepStrictEqual(
        receipts.map((one) => one.state),
        ['confirmed', 'failed'],
      )
    }).pipe(Effect.provide(h.layer))
  })

  it.live('takes a review task’s latest card where none is named, and won’t approve a pull request Althar’s account opened', () => {
    const h = on('github')
    const own = h.host.addPullRequest({ path: ['meridian', 'api'], title: 'Mine', author: 'you', headSha: 'd'.repeat(40) })
    return Effect.gen(function* () {
      const { access, turn } = yield* h.session
      const saved = yield* card(h, access.projectId, own.url, own.headSha)
      const message = yield* turn('Post it')
      const reviewing = { ...access, taskId: saved.taskId }
      assert.include(yield* callTool(reviewing, 'post_review', { verdict: 'approve', message }), 'cannot approve')
      assert.include(yield* callTool(reviewing, 'post_review', { verdict: 'request_changes', message }), '"verdict":"changes"')
    }).pipe(Effect.provide(h.layer))
  })
})
