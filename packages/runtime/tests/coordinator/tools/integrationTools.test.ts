import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { Fetch } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId } from '@althar/domain'
import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { timestamp } from '../../../src/store/records/records'
import { agentFolderOf } from '../../../src/sessions/input/sentFiles'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, repository, runtime, turnsFor } from '../../support/support'

interface Call {
  readonly url: string
  readonly method: string
  readonly body: Readonly<Record<string, unknown>>
  readonly headers: Headers
}
const harness = (answer: (call: Call) => unknown = () => ({ data: { viewer: { id: 'me' } } })) => {
  const github = makeFakeService()
  github.addRepository(['meridian', 'api'])
  const pull = github.addPullRequest({ path: ['meridian', 'api'], title: 'Fix retries', author: 'colleague', headSha: 'a'.repeat(40) })
  const linear = makeFakeService({ product: 'linear' })
  linear.addIssue({ ref: 'MER-1', title: 'Retry uploads' })
  const sent: Array<Call> = []
  const fetch: Fetch = async (url, init = {}) => {
    const body =
      typeof init.body === 'string'
        ? Schema.decodeUnknownSync(Schema.fromJsonString(Schema.Record(Schema.String, Schema.Unknown)))(init.body)
        : {}
    const call = { url, method: init.method ?? 'GET', body, headers: new Headers(init.headers) }
    sent.push(call)
    return new Response(JSON.stringify(answer(call)), { status: 200 })
  }
  return { github, linear, pull, sent, layer: runtime(':memory:', {}, { connectors: fakeConnectors({ github, linear }, { fetch }) }) }
}

const coordinator = Effect.gen(function* () {
  const connections = yield* Connections
  const instance = yield* Instance
  yield* connections.connectToken({
    product: 'github',
    token: 'github-test-token',
    actorId: instance.personId,
    webUrl: 'https://github.com',
  })
  yield* connections.connectToken({ product: 'linear', token: 'linear-test-token', actorId: instance.personId })
  const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const threadId = yield* (yield* Coordinator).thread(project.projectId)
  const access: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, taskId: null, sessionId: 'none' }
  return yield* turnsFor(access)
})

describe('the lead and coordinator’s integrations over MCP', () => {
  it.live('edits a GitHub comment after matching its API issue URL to the browser issue reference', () => {
    const h = harness((call) =>
      call.method === 'GET' && call.url.includes('/issues/comments/')
        ? { id: 42, issue_url: 'https://api.github.com/repos/meridian/api/issues/12' }
        : { id: 42, body: 'Corrected' },
    )
    const issue = h.github.addIssue({ ref: 'meridian/api#12', title: 'Retry once' })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Correct that GitHub issue comment')
      assert.include(
        yield* callTool(access, 'edit_issue_comment', { issue: issue.url, comment: '42', body: 'Corrected', message }),
        'Corrected',
      )
      assert.lengthOf(
        h.sent.filter((one) => one.method === 'PATCH'),
        1,
      )
    }).pipe(Effect.provide(h.layer))
  })
  it.live('posts an existing review card once and settles its task without leaving a duplicate card to post', () => {
    const h = harness()
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const projects = yield* Projects
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: access.projectId,
        title: 'Review retries',
        draft: true,
      })
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      yield* sql`UPDATE tasks SET state = 'open' WHERE id = ${task.taskId}`
      yield* sql`UPDATE folders SET access = 'read' WHERE task_id = ${task.taskId}`
      const connections = yield* (yield* Connections).list
      const connection = connections.find((one) => one.product === 'github')
      assert.isDefined(connection)
      const draft = yield* newId(Ids.reviewDraft)
      const at = yield* timestamp
      yield* sql`INSERT INTO review_drafts ${sql.insert({ id: draft, projectId: access.projectId, taskId: task.taskId, threadId: task.threadId, connectionId: connection?.id ?? '', product: 'github', repository: 'meridian/api', number: h.pull.number, url: h.pull.url, title: h.pull.title, author: 'colleague', outside: 0, headCommit: h.pull.headSha, drafter: null, account: null, suggested: 'approve', verdict: null, summary: 'Reviewed retries', comments: '[]', state: 'pending', draftedByActorId: instance.systemId, createdAt: at, updatedAt: at })}`
      const message = yield* turn('Post the review card')
      assert.include(
        yield* callTool(access, 'post_review', {
          pull_request: h.pull.url,
          verdict: 'comment',
          body: 'Do not post a separate review',
          commit: h.pull.headSha,
          message,
        }),
        `This pull request has review draft ${draft}`,
      )
      assert.include(yield* callTool(access, 'post_review', { draft, message }), '"state":"posted"')
      assert.include(yield* callTool(access, 'post_review', { draft, message }), '"state":"posted"')
      assert.lengthOf(h.github.reviewsPosted, 1)
      assert.strictEqual((yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`)[0]?.state, 'done')
      assert.strictEqual((yield* sql<{ state: string }>`SELECT state FROM review_drafts WHERE id = ${draft}`)[0]?.state, 'posted')
    }).pipe(Effect.provide(h.layer))
  })
  it.live('reads through the connection without leaking its credential and refuses unasked writes', () => {
    const h = harness((call) => (call.url.endsWith('/user') ? { id: 'me' } : { items: [{ text: 'Read this' }] }))
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      yield* turn('News', 'news')
      assert.include(yield* callTool(access, 'code_host_api', { connection: 'github', path: '/repos/meridian/api/issues' }), 'Read this')
      assert.include(yield* callTool(access, 'list_integrations'), 'linear')
      assert.notInclude(yield* callTool(access, 'list_integrations'), 'github-test-token')
      const denied = yield* callTool(access, 'code_host_api', {
        connection: 'github',
        method: 'POST',
        path: '/repos/meridian/api/issues',
        body: { title: 'New' },
      })
      assert.match(denied, /person|message|word/i)
      assert.isFalse(h.sent.some((one) => one.method === 'POST'))
      assert.strictEqual(h.sent[0]?.headers.get('authorization'), 'Bearer github-test-token')
    }).pipe(Effect.provide(h.layer))
  })

  it.live('classifies a GraphQL mutation as a write and records it once across repeated calls', () => {
    const h = harness((call) =>
      String(call.body['query']).includes('mutation')
        ? { data: { result: { success: true, issue: { id: 'i' } } } }
        : { data: { viewer: { id: 'me' } } },
    )
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const args = {
        connection: 'linear',
        query: 'mutation { result: issueUpdate(id: "MER-1", input: { title: "New" }) { success issue { id } } }',
      }
      yield* turn('News', 'news')
      assert.match(yield* callTool(access, 'tracker_api', args), /message|person|word/i)
      assert.lengthOf(h.sent, 0)
      const message = yield* turn('Rename MER-1')
      const first = yield* callTool(access, 'tracker_api', { ...args, message })
      assert.include(first, 'success')
      assert.strictEqual(yield* callTool(access, 'tracker_api', { ...args, message }), first)
      assert.lengthOf(
        h.sent.filter((one) => String(one.body['query']).includes('mutation')),
        1,
      )
      const sql = yield* SqlClient.SqlClient
      assert.strictEqual(
        (yield* sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE operation = 'tracker_api'`)[0]?.state,
        'confirmed',
      )
    }).pipe(Effect.provide(h.layer))
  })

  it.live('keeps a lost write uncertain instead of sending a duplicate', () => {
    let mutations = 0
    const h = harness((call) => {
      if (String(call.body['query']).includes('mutation')) {
        mutations++
        throw new Error('Connection lost after the write')
      }
      return { data: { viewer: { id: 'me' } } }
    })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Create the project')
      const args = { connection: 'linear', entity: 'project', data: { name: 'Uploads', teamIds: ['team'] }, message }
      assert.match(yield* callTool(access, 'save_linear_resource', args), /uncertain|lost|read back/i)
      assert.match(yield* callTool(access, 'save_linear_resource', args), /earlier|lost|twice/i)
      assert.strictEqual(mutations, 1)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('pages full discussions and makes resources, relationships and comment operations available to leads too', () => {
    const full = 'Paragraph\n\n' + 'x'.repeat(1400)
    const h = harness((call) => {
      const query = String(call.body['query'])
      if (query.includes('comments(first:'))
        return {
          data: {
            issue: {
              comments: {
                nodes: [{ id: 'comment-id', body: full, parent: { id: 'root' } }],
                pageInfo: { hasNextPage: true, endCursor: 'after' },
              },
            },
          },
        }
      if (query.includes('mutation')) return { data: { result: { success: true, id: 'saved' } } }
      return {
        data: {
          viewer: { id: 'me' },
          comment: { id: 'comment-id', issue: { id: 'issue-1' }, parent: null },
          result: { id: 'doc', content: full },
          issue: { result: { nodes: [], pageInfo: { hasNextPage: false, endCursor: null } } },
        },
      }
    })
    return Effect.gen(function* () {
      const session = yield* coordinator
      const access = { ...session.access, role: 'lead' as const }
      const message = yield* session.turn('Update the spec and link MER-1 to MER-2; reply and correct the comment')
      const discussion = yield* callTool(access, 'read_issue_comments', { issue: 'MER-1', cursor: 'before' })
      assert.include(discussion, JSON.stringify(full).slice(1, -1))
      assert.include(discussion, 'comment-id')
      assert.include(discussion, 'after')
      assert.include(yield* callTool(access, 'read_linear_resource', { entity: 'document', id: 'doc' }), 'Paragraph')
      assert.include(
        yield* callTool(access, 'save_linear_resource', { entity: 'document', id: 'doc', data: { content: 'New spec' }, message }),
        'success',
      )
      assert.include(
        yield* callTool(access, 'change_issue_relation', { issue: 'MER-1', related: 'MER-2', type: 'blocks', message }),
        'success',
      )
      assert.include(
        yield* callTool(access, 'reply_to_issue_comment', { issue: 'MER-1', comment: 'root', body: 'Reply', message }),
        'success',
      )
      assert.include(
        yield* callTool(access, 'edit_issue_comment', { issue: 'MER-1', comment: 'comment-id', body: 'Correction', message }),
        'success',
      )
    }).pipe(Effect.provide(h.layer))
  })

  it.live('sends what an agent wrote without its credit lines or what looks like a credential, and what was there before as it was', () => {
    const credit = 'Co-Authored-By: Claude <noreply@anthropic.com>'
    const secret = 'Authorization: Basic made-up-for-a-test'
    const footer = '🤖 Generated with [Claude Code](https://claude.com/claude-code)'
    const h = harness((call) =>
      String(call.body['query']).includes('mutation')
        ? { data: { result: { success: true, id: 'saved' } } }
        : {
            data: {
              viewer: { id: 'me' },
              comment: { id: 'c', issue: { id: 'issue-1' }, parent: null },
              result: { id: 'doc', title: 'Plan', content: `Old.\n\n${footer}\n\n${secret}` },
            },
          },
    )
    const sent = () => h.sent.filter((one) => String(one.body['query']).includes('mutation')).at(-1)?.body
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Write it all up')
      const input = () => (sent()?.['variables'] as { readonly input: Readonly<Record<string, unknown>> } | undefined)?.input
      for (const [tool, comment] of [
        ['edit_issue_comment', 'c'],
        ['reply_to_issue_comment', 'root'],
      ] as const) {
        yield* callTool(access, tool, { issue: 'MER-1', comment, body: `See ${secret}\n\n${credit}`, message })
        assert.strictEqual(input()?.['body'], 'See Authorization: Basic [REDACTED]', tool)
      }
      const save = (data: Record<string, unknown>, id?: string) =>
        callTool(access, 'save_linear_resource', { entity: 'document', ...(id === undefined ? {} : { id }), data, message })
      yield* save({ title: 'Plan', content: `New: ${secret}\n\n${credit}` })
      assert.deepStrictEqual(input(), { title: 'Plan', content: 'New: Authorization: Basic [REDACTED]' })
      // Set in place of what a teammate wrote, their footer and their words stay theirs.
      yield* save({ content: `New.\n\n${footer}\n\n${secret}` }, 'doc')
      assert.deepStrictEqual(input(), { content: `New.\n\n${footer}\n\n${secret}` })
      // A raw call goes as it was made, its texts without the credential alone.
      yield* callTool(access, 'tracker_api', {
        connection: 'linear',
        query: `mutation { # "one"\n  commentCreate(input: { issueId: "issue-1", body: "Say \\"${secret}\\"" }) { success } }`,
        variables: { list: [{ body: `${secret}\n\n${credit}` }, 7, null] },
        message,
      })
      assert.deepStrictEqual(sent(), {
        query:
          'mutation { # "one"\n  commentCreate(input: { issueId: "issue-1", body: "Say \\"Authorization: Basic [REDACTED]\\"" }) { success } }',
        variables: { list: [{ body: `Authorization: Basic [REDACTED]\n\n${credit}` }, 7, null] },
      })
      const kept = yield* (yield* SqlClient.SqlClient)<{ request: string }>`SELECT request FROM mutation_receipts`
      assert.notInclude(kept.map((one) => one.request).join('\n'), `See ${secret}`)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('finds PRs beyond a project and explicitly pages or partitions the search window', () => {
    const h = harness(() => ({
      total_count: 1500,
      incomplete_results: false,
      items: [{ number: 47, repository_url: 'https://github.test/another/repo' }],
    }))
    return Effect.gen(function* () {
      const { access } = yield* coordinator
      const first = yield* callTool(access, 'search_pull_requests', { query: 'org:meridian updated:>=2026-11-01' })
      assert.include(first, '"next_page":2')
      assert.include(first, '"partition_required":true')
      const last = yield* callTool(access, 'search_pull_requests', { query: 'org:meridian', page: 10 })
      assert.include(last, '"window_exhausted":true')
      assert.include(last, '"next_page":null')
      assert.match(yield* callTool(access, 'search_pull_requests', { query: 'org:meridian', page: 11 }), /Split|1000/)
      assert.include(h.sent[0]?.url ?? '', encodeURIComponent('is:pr org:meridian updated:>=2026-11-01'))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('requests reviews, resolves conversations and returns a PR to draft on the person’s word', () => {
    const h = harness((call) =>
      call.url.endsWith('/user')
        ? { id: 'me' }
        : call.method === 'GET'
          ? { node_id: 'PR_node', version: 1 }
          : String(call.body['query']).includes('mutation')
            ? { data: { result: { thread: { id: 'thread', isResolved: true }, pullRequest: { isDraft: true } } } }
            : String(call.body['query']).includes('node(id:')
              ? { data: { node: { pullRequest: { url: 'https://github.com/meridian/api/pull/1' } } } }
              : { requested_reviewers: ['ada'] },
    )
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Ask Ada to review this; resolve the thread and put it back in draft')
      assert.include(
        yield* callTool(access, 'request_pull_request_reviewers', { pull_request: h.pull.url, reviewers: ['ada'], message }),
        'ada',
      )
      assert.include(
        yield* callTool(access, 'resolve_review_thread', { pull_request: h.pull.url, thread: 'thread', message }),
        'isResolved',
      )
      assert.include(yield* callTool(access, 'mark_pull_request_draft', { pull_request: h.pull.url, message }), 'isDraft')
      assert.isTrue(h.sent.some((one) => one.url.endsWith('/requested_reviewers')))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('posts an explicitly requested review of the commit read, refuses a moved head and self-approval', () => {
    const h = harness()
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Approve the colleague’s change')
      assert.include(
        yield* callTool(access, 'post_review', {
          pull_request: h.pull.url,
          verdict: 'approve',
          body: 'Reviewed',
          commit: h.pull.headSha,
          message,
        }),
        'id',
      )
      assert.lengthOf(h.github.reviewsPosted, 1)
      assert.match(
        yield* callTool(access, 'post_review', {
          pull_request: h.pull.url,
          verdict: 'comment',
          body: 'Old review',
          commit: 'b'.repeat(40),
          message,
        }),
        /head moved/i,
      )
      const own = h.github.addPullRequest({ path: ['meridian', 'api'], title: 'Own change', author: 'you', headSha: 'c'.repeat(40) })
      assert.match(
        yield* callTool(access, 'post_review', { pull_request: own.url, verdict: 'approve', body: 'No', commit: own.headSha, message }),
        /cannot approve/,
      )
      assert.lengthOf(h.github.reviewsPosted, 1)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('refuses host writes it can’t make as asked, before anything is sent for them', () => {
    const h = harness((call) => {
      const query = String(call.body['query'])
      const variables = call.body['variables'] as { readonly id?: string } | undefined
      if (call.url.endsWith('/user')) return { id: 'me' }
      if (call.url.includes('/search/issues')) return { total_count: 0, incomplete_results: false, items: [] }
      if (query.includes('node(id:'))
        return { data: { node: { pullRequest: { url: variables?.id === 'elsewhere' ? `${h.pull.url}0` : h.pull.url } } } }
      if (query.includes('mutation')) return { data: { result: { thread: { id: 'thread', isResolved: false } } } }
      return { node_id: 'PR_node' }
    })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Tidy up the retries pull request')
      const refusedFor = (name: string, input: Readonly<Record<string, unknown>>, words: RegExp) =>
        Effect.gen(function* () {
          assert.match(yield* callTool(access, name, { message, ...input }), words)
        })
      const writes = () => h.sent.filter((one) => one.method !== 'GET' && !String(one.body['query']).startsWith('query')).length
      const before = writes()
      // Search: a page before the first, and a limit below one is taken as one.
      yield* refusedFor('search_pull_requests', { query: 'org:meridian', page: 0 }, /positive integer/)
      assert.include(yield* callTool(access, 'search_pull_requests', { query: 'org:meridian', limit: 0 }), '"next_page":null')
      assert.include(h.sent.at(-1)?.url ?? '', 'per_page=1&')
      // Reviewers: none named, or a link on no connected host.
      yield* refusedFor('request_pull_request_reviewers', { pull_request: h.pull.url }, /at least one reviewer/)
      yield* refusedFor(
        'request_pull_request_reviewers',
        { pull_request: 'https://elsewhere.test/meridian/api/pull/1', reviewers: ['ada'] },
        /pull request link/,
      )
      // Threads: none named, or one on another pull request.
      yield* refusedFor('resolve_review_thread', { pull_request: h.pull.url }, /thread ID/)
      yield* refusedFor('resolve_review_thread', { pull_request: h.pull.url, thread: 'elsewhere' }, /another pull request/)
      // Drafts: only an open pull request becomes one.
      const closed = h.github.addPullRequest({ path: ['meridian', 'api'], title: 'Old', author: 'colleague', state: 'closed' })
      yield* refusedFor('mark_pull_request_draft', { pull_request: closed.url }, /Only an open/)
      // Reviews: a saved card takes only a verdict; a new review needs all of itself, on lines that exist.
      yield* refusedFor('post_review', { draft: 'review-draft-none', body: 'Changed' }, /saved card/)
      yield* refusedFor('post_review', { draft: 'review-draft-none' }, /No review draft/)
      yield* refusedFor('post_review', { pull_request: h.pull.url, verdict: 'comment' }, /Give a draft ID/)
      const review = { pull_request: h.pull.url, verdict: 'comment', body: 'Reviewed', commit: h.pull.headSha }
      yield* refusedFor('post_review', { ...review, comments: [{ path: 'src/retry.ts', line: 0, body: 'Here' }] }, /positive integers/)
      assert.strictEqual(writes(), before)
      assert.lengthOf(h.github.reviewsPosted, 0)
      // Reopening a thread of its own pull request asks GitHub to unresolve it.
      assert.include(
        yield* callTool(access, 'resolve_review_thread', { pull_request: h.pull.url, thread: 'thread', resolved: false, message }),
        'isResolved',
      )
      assert.isTrue(h.sent.some((one) => String(one.body['query']).includes('unresolveReviewThread')))
      // A pull request already in draft is left as it is.
      const drafted = h.github.addPullRequest({ path: ['meridian', 'api'], title: 'Drafted', author: 'colleague', draft: true })
      assert.include(yield* callTool(access, 'mark_pull_request_draft', { pull_request: drafted.url, message }), 'already a draft')
    }).pipe(Effect.provide(h.layer))
  })

  it.live('keeps Linear’s own tools to Linear, and to what they need', () => {
    const h = harness()
    const issue = h.github.addIssue({ ref: 'meridian/api#12', title: 'Retry once' })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Relate the retry issues')
      assert.match(yield* callTool(access, 'read_linear_resource', { entity: 'document' }), /Name the resource ID/)
      assert.match(yield* callTool(access, 'change_issue_relation', { issue: 'MER-1', message }), /related and type/)
      assert.match(yield* callTool(access, 'read_issue_relations', { issue: issue.url }), /uses Linear/)
      assert.match(
        yield* callTool(access, 'change_issue_relation', { issue: issue.url, related: 'MER-1', type: 'related', message }),
        /uses Linear/,
      )
      assert.lengthOf(h.sent, 0)
      // Read, a page on from where the last ended, in the direction asked.
      yield* callTool(access, 'read_issue_relations', { issue: 'MER-1', direction: 'incoming', cursor: 'after-one' })
      yield* callTool(access, 'list_linear_resource', { entity: 'document', cursor: 'after-one', limit: 500 })
      assert.lengthOf(h.sent, 2)
      assert.isTrue(h.sent.every((one) => JSON.stringify(one.body).includes('after-one')))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('rejects uploading files outside the caller’s folder before preparing a remote upload', () => {
    const h = harness()
    const outside = mkdtempSync(join(tmpdir(), 'althar-attachment-outside-'))
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const { folder } = yield* agentFolderOf(access.threadId)
      assert.isNotNull(folder)
      if (folder === null) return
      mkdirSync(folder, { recursive: true })
      writeFileSync(join(folder, 'report.txt'), 'Report')
      const file = join(outside, 'report.txt')
      writeFileSync(file, 'Outside report')
      const message = yield* turn('Attach the report')
      const denied = yield* callTool(access, 'upload_issue_attachment', { issue: 'MER-1', path: file, message })
      assert.include(denied, 'working folder')
      assert.lengthOf(h.sent, 0)
    }).pipe(Effect.provide(h.layer), Effect.ensuring(Effect.sync(() => removeTreeSync(outside))))
  })

  it.live('refuses a Linear resource, relation or connection it can’t name, before asking the service', () => {
    const h = harness()
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Update the plan')
      assert.include(yield* callTool(access, 'read_linear_resource', { entity: 'document' }), 'Name the resource ID')
      for (const data of [undefined, {}])
        assert.include(yield* callTool(access, 'save_linear_resource', { entity: 'document', data, message }), 'Give data')
      for (const asked of [{}, { related: 'MER-2' }, { type: 'blocks' }])
        assert.include(yield* callTool(access, 'change_issue_relation', { issue: 'MER-1', message, ...asked }), 'Give related and type')
      // An issue no tracker has is said so, by the name it was asked by.
      assert.strictEqual(
        yield* callTool(access, 'read_issue_comments', { issue: 'MER-99' }),
        'Althar can’t read MER-99: no connected tracker has it.',
      )
      assert.include(yield* callTool(access, 'tracker_api', { connection: 'nowhere', path: '/x' }), 'Name one connected tracker')
      // GitHub and Linear are both here: one of the two has to be named.
      assert.include(yield* callTool(access, 'tracker_api', { path: '/x' }), 'Name one connected tracker')
      assert.lengthOf(h.sent, 0)
    }).pipe(Effect.provide(h.layer))
  })

  it.live('lists resources from a cursor with Linear’s filter, creates one without an ID, and removes a relation by its ID', () => {
    const h = harness((call) =>
      String(call.body['query']).includes('mutation')
        ? { data: { result: { success: true, id: 'saved' } } }
        : { data: { viewer: { id: 'me' }, result: { nodes: [] }, issue: { result: { nodes: [] } } } },
    )
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      yield* callTool(access, 'list_linear_resource', { entity: 'project', cursor: 'next', filter: { name: { eq: 'Uploads' } }, limit: 7 })
      assert.deepStrictEqual(h.sent.at(-1)?.body['variables'], { first: 7, after: 'next', filter: { name: { eq: 'Uploads' } } })
      yield* callTool(access, 'read_issue_relations', { issue: 'MER-1', direction: 'incoming', cursor: 'on' })
      assert.include(String(h.sent.at(-1)?.body['query']), 'inverseRelations')
      const message = yield* turn('Create the document and unlink MER-1')
      assert.include(yield* callTool(access, 'save_linear_resource', { entity: 'document', data: { title: 'Plan' }, message }), 'success')
      assert.include(yield* callTool(access, 'change_issue_relation', { issue: 'MER-1', remove: 'relation-1', message }), 'success')
    }).pipe(Effect.provide(h.layer))
  })

  it.live('keeps GitHub issues to what GitHub does: no Linear relations, no comment of another issue, attachments in comments', () => {
    const h = harness((call) =>
      call.url.includes('/issues/comments/')
        ? { id: 42, issue_url: 'https://api.github.com/repos/meridian/api/issues/99' }
        : call.url.includes('/comments')
          ? [{ id: 1, body: 'A screenshot', created_at: '2026-10-01T09:00:00Z', updated_at: '2026-10-01T09:00:00Z' }]
          : { id: 'me' },
    )
    const issue = h.github.addIssue({ ref: 'meridian/api#12', title: 'Retry once' })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Tidy that GitHub issue')
      assert.include(yield* callTool(access, 'read_issue_relations', { issue: issue.url }), 'uses Linear')
      assert.include(yield* callTool(access, 'change_issue_relation', { issue: issue.url, remove: 'relation-1', message }), 'uses Linear')
      assert.include(
        yield* callTool(access, 'edit_issue_comment', { issue: issue.url, comment: '42', body: 'Corrected', message }),
        'another issue',
      )
      const attachments = yield* callTool(access, 'read_issue_attachments', { issue: issue.url })
      assert.include(attachments, '"source":"comments"')
      assert.include(attachments, 'A screenshot')
      assert.isFalse(h.sent.some((one) => one.method !== 'GET'))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('refuses a Linear comment of another issue, and an attachment that isn’t a file of at most 5 MiB', () => {
    const h = harness(() => ({ data: { comment: { id: 'c', issue: { id: 'another' }, parent: null } } }))
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const { folder } = yield* agentFolderOf(access.threadId)
      assert.isNotNull(folder)
      if (folder === null) return
      mkdirSync(join(folder, 'reports'), { recursive: true })
      writeFileSync(join(folder, 'large.bin'), new Uint8Array(5 * 1024 * 1024 + 1))
      const message = yield* turn('Attach the report and correct the comment')
      assert.include(
        yield* callTool(access, 'edit_issue_comment', { issue: 'MER-1', comment: 'c', body: 'Corrected', message }),
        'another issue',
      )
      for (const path of ['reports', 'large.bin'])
        assert.include(yield* callTool(access, 'upload_issue_attachment', { issue: 'MER-1', path, message }), 'at most 5 MiB')
      assert.include(yield* callTool(access, 'upload_issue_attachment', { issue: 'MER-1', path: 'absent.txt', message }), 'ENOENT')
      assert.isFalse(h.sent.some((one) => String(one.body['query']).includes('mutation')))
    }).pipe(Effect.provide(h.layer))
  })
})

describe('integration reads and checked writes', () => {
  it.live('creates a Linear document and removes a relation, refusing missing data before contacting Linear', () => {
    const h = harness((call) => {
      const query = String(call.body['query'])
      if (query.includes('documentCreate')) return { data: { result: { success: true, document: { id: 'new-doc' } } } }
      if (query.includes('issueRelationDelete')) return { data: { result: { success: true } } }
      if (query.includes('issueRelations')) return { data: { result: { nodes: [{ id: 'old-relation' }] } } }
      return { data: { viewer: { id: 'me' } } }
    })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Create the release notes and remove the obsolete relation')
      assert.include(yield* callTool(access, 'save_linear_resource', { entity: 'document', message }), 'Give data')
      assert.include(yield* callTool(access, 'save_linear_resource', { entity: 'document', data: {}, message }), 'Give data')
      assert.include(
        yield* callTool(access, 'change_issue_relation', { issue: 'MER-1', related: 'MER-2', message }),
        'Give related and type',
      )
      assert.lengthOf(h.sent, 0)
      assert.include(
        yield* callTool(access, 'save_linear_resource', {
          entity: 'document',
          data: { title: 'Release notes' },
          message,
        }),
        'new-doc',
      )
      assert.include(yield* callTool(access, 'change_issue_relation', { issue: 'MER-1', remove: 'old-relation', message }), 'success')
      yield* callTool(access, 'read_issue_relations', { issue: 'MER-1' })
      yield* callTool(access, 'list_linear_resource', { entity: 'document', filter: { title: { eq: 'Release notes' } } })
      const calls = h.sent.map(({ body }) => body)
      assert.isTrue(
        calls.some(
          ({ query, variables }) => String(query).includes('documentCreate') && JSON.stringify(variables).includes('Release notes'),
        ),
      )
      assert.isTrue(
        calls.some(
          ({ query, variables }) => String(query).includes('issueRelationDelete') && JSON.stringify(variables).includes('old-relation'),
        ),
      )
      assert.isTrue(calls.some(({ query }) => String(query).includes('relations(')))
      assert.isTrue(calls.some(({ variables }) => JSON.stringify(variables)?.includes('"filter":{"title":{"eq":"Release notes"}}')))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('reads attachments as a paged resource or as links in GitHub comments', () => {
    const h = harness((call) =>
      call.url.includes('/comments')
        ? [{ id: 42, body: '[Report](https://files.test/report)', user: { login: 'ada' } }]
        : { data: { issue: { attachments: { nodes: [{ id: 'a1', title: 'Report' }], pageInfo: { hasNextPage: false } } } } },
    )
    const issue = h.github.addIssue({ ref: 'meridian/api#12', title: 'Retry once' })
    return Effect.gen(function* () {
      const { access } = yield* coordinator
      assert.include(yield* callTool(access, 'read_issue_attachments', { issue: issue.url }), '"source":"comments"')
      assert.include(yield* callTool(access, 'read_issue_attachments', { issue: issue.url }), '[Report]')
      assert.include(yield* callTool(access, 'read_issue_attachments', { issue: 'MER-1' }), '"title":"Report"')
      assert.deepStrictEqual(h.sent.at(-1)?.body['variables'], { id: 'issue-1', first: 50, after: null })
      assert.include(yield* callTool(access, 'read_issue_attachments', { issue: 'MER-1', cursor: 'last', limit: 1 }), '"id":"a1"')
      assert.deepStrictEqual(h.sent.at(-1)?.body['variables'], { id: 'issue-1', first: 1, after: 'last' })
    }).pipe(Effect.provide(h.layer))
  })

  it.live('refuses to edit a comment from another issue or a comment that no longer has an issue', () => {
    const h = harness((call) =>
      call.url.includes('/comments/')
        ? { issue_url: 'https://api.github.com/repos/meridian/api/issues/99' }
        : { data: { comment: { issue: null } } },
    )
    const issue = h.github.addIssue({ ref: 'meridian/api#12', title: 'Retry once' })
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Correct the retry comment')
      for (const target of [issue.url, 'MER-1']) {
        assert.include(
          yield* callTool(access, 'edit_issue_comment', {
            issue: target,
            comment: '42',
            body: 'Retry once',
            message,
          }),
          'That comment belongs to another issue',
        )
      }
      assert.lengthOf(h.sent, 2)
      assert.isFalse(h.sent.some(({ body, method }) => method === 'PATCH' || String(body['query']).includes('mutation')))
    }).pipe(Effect.provide(h.layer))
  })

  it.live('explains when a conversation has no attachment folder and rejects folders or oversized files', () => {
    const h = harness()
    return Effect.gen(function* () {
      const { access, turn } = yield* coordinator
      const message = yield* turn('Attach the report')
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: access.projectId,
        title: 'Draft without a folder',
        draft: true,
      })
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE folders SET path = ${join(tmpdir(), task.taskId, 'missing')} WHERE task_id = ${task.taskId}`
      const lead = yield* turnsFor({ ...access, role: 'lead', taskId: task.taskId, threadId: task.threadId, sessionId: 'none' })
      const upload = (path: string) => callTool(access, 'upload_issue_attachment', { issue: 'MER-1', path, message })
      assert.include(yield* callTool(lead.access, 'upload_issue_attachment', { issue: 'MER-1', path: 'report.txt' }), 'no working folder')
      const { folder } = yield* agentFolderOf(access.threadId)
      if (folder === null) return assert.fail('the coordinator should have a folder')
      mkdirSync(folder, { recursive: true })
      assert.include(yield* upload('.'), 'Choose a regular file')
      writeFileSync(join(folder, 'oversized.txt'), Buffer.alloc(5 * 1024 * 1024 + 1))
      assert.include(yield* upload('oversized.txt'), 'at most 5 MiB')
      assert.include(yield* upload('missing.txt'), 'ENOENT')
      assert.lengthOf(h.sent, 0)
    }).pipe(Effect.provide(h.layer))
  })
})
