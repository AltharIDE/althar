import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { Product } from '../../src/model/model'
import { stubFetch, type Route, variablesOf } from '../stub'
import { issueCommentRequest, makeServiceApi, readIssueDiscussion } from '../held'

const at = (product: Product, root: string, routes: ReadonlyArray<Route>) => {
  const { fetch, sent } = stubFetch(routes)
  return {
    api: makeServiceApi(product, { fetch, apiUrl: root, webUrl: root, credential: Effect.succeed({ kind: 'bearer', token: 't' }) }),
    sent,
  }
}

describe('complete issue discussions', () => {
  it.effect('reports an invalid continuation instead of silently losing older comments', () =>
    Effect.gen(function* () {
      const { api } = at('linear', 'https://api.linear.app', [
        [
          'POST',
          'https://api.linear.app/graphql',
          { json: { data: { issue: { comments: { nodes: [{ id: 'c' }], pageInfo: { hasNextPage: true, endCursor: null } } } } } },
        ],
      ])
      assert.strictEqual((yield* Effect.flip(readIssueDiscussion('linear', api, { id: 'i', ref: 'DEV-1' }))).reason, 'invalid_response')
    }),
  )
  it.effect('keeps long Linear comments, thread roots and a continuation beyond ten comments', () =>
    Effect.gen(function* () {
      const comments = Array.from({ length: 25 }, (_, i) => ({ id: `c${i}`, body: `line\n\n${'x'.repeat(2000)}`, parent: { id: 'root' } }))
      const { api, sent } = at('linear', 'https://api.linear.app', [
        [
          'POST',
          'https://api.linear.app/graphql',
          { json: { data: { issue: { comments: { nodes: comments, pageInfo: { hasNextPage: true, endCursor: 'next' } } } } } },
        ],
      ])
      const answer = yield* readIssueDiscussion('linear', api, { id: 'i1', ref: 'DEV-1' }, { limit: 25, cursor: 'before' })
      assert.deepStrictEqual(answer, { comments, next: 'next' })
      assert.deepStrictEqual(variablesOf(sent[0]), { id: 'i1', first: 25, after: 'before' })
    }),
  )

  it.effect('pages GitHub and GitLab discussions with stable comment IDs', () =>
    Effect.gen(function* () {
      for (const product of ['github', 'gitlab'] as const) {
        const root = product === 'github' ? 'https://api.github.com' : 'https://gitlab.com/api/v4'
        const path =
          product === 'github'
            ? '/repos/a/b/issues/12/comments?per_page=2&page=2'
            : '/projects/a%2Fb/issues/12/discussions?per_page=2&page=2'
        const comments = [
          { id: 3, body: 'three' },
          { id: 4, body: 'four' },
        ]
        const { api } = at(product, root, [
          [
            'GET',
            root + path,
            {
              json:
                product === 'github'
                  ? comments
                  : comments.map((note) => ({ id: `thread-${note.id}`, individual_note: false, notes: [note] })),
            },
          ],
        ])
        assert.deepStrictEqual(yield* readIssueDiscussion(product, api, { id: 'i', ref: 'a/b#12' }, { cursor: '2', limit: 2 }), {
          comments: product === 'github' ? comments : comments.map((note) => ({ ...note, threadId: `thread-${note.id}` })),
          next: '3',
        })
        assert.strictEqual(
          (yield* Effect.flip(readIssueDiscussion(product, api, { id: 'i', ref: 'a/b#12' }, { cursor: 'bad' }))).reason,
          'rejected',
        )
      }
    }),
  )

  it.effect('pages Jira by its returned offset and total and preserves ADF Markdown', () =>
    Effect.gen(function* () {
      const { api } = at('jira_cloud', 'https://jira.test/rest/api/3', [
        [
          'GET',
          'https://jira.test/rest/api/3/issue/DEV-1/comment?orderBy=created&startAt=20&maxResults=20',
          {
            json: {
              startAt: 20,
              total: 41,
              comments: [
                {
                  id: 'c',
                  body: { type: 'doc', version: 1, content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Full text' }] }] },
                },
              ],
            },
          },
        ],
      ])
      const page = yield* readIssueDiscussion('jira_cloud', api, { id: 'i', ref: 'DEV-1' }, { cursor: '20', limit: 20 })
      assert.strictEqual(page.next, '21')
      assert.strictEqual(page.comments[0]?.['body'], 'Full text')
    }),
  )

  it.effect('continues Trello from its last action, and ends an empty page', () =>
    Effect.gen(function* () {
      const { api } = at('trello', 'https://api.trello.com/1', [
        [
          'GET',
          'https://api.trello.com/1/cards/card/actions?filter=commentCard&limit=1&memberCreator=true&before=cursor',
          { json: [{ id: 'next', data: { text: 'Full text' } }] },
        ],
        ['GET', 'https://api.trello.com/1/cards/card/actions?filter=commentCard&limit=1&memberCreator=true&before=next', { json: [] }],
      ])
      assert.strictEqual(
        (yield* readIssueDiscussion('trello', api, { id: 'card', ref: 'card' }, { cursor: 'cursor', limit: 1 })).next,
        'next',
      )
      assert.isNull((yield* readIssueDiscussion('trello', api, { id: 'card', ref: 'card' }, { cursor: 'next', limit: 1 })).next)
    }),
  )

  it.effect('continues ClickUp from the oldest comment of a full page, and refuses a cursor it didn’t give', () =>
    Effect.gen(function* () {
      const full = Array.from({ length: 25 }, (_, n) => ({ id: `c${n}`, comment_text: 'Full text', date: String(2000 - n) }))
      const { api, sent } = at('clickup', 'https://api.clickup.com/api/v2', [
        ['GET', 'https://api.clickup.com/api/v2/task/abc/comment', { json: { comments: full } }],
        ['GET', 'https://api.clickup.com/api/v2/task/abc/comment?start=1976&start_id=c24', { json: { comments: [full[0]] } }],
      ])
      assert.strictEqual((yield* readIssueDiscussion('clickup', api, { id: 'abc', ref: 'abc' })).next, '1976:c24')
      assert.isNull((yield* readIssueDiscussion('clickup', api, { id: 'abc', ref: 'abc' }, { cursor: '1976:c24' })).next)
      assert.strictEqual(
        (yield* Effect.flip(readIssueDiscussion('clickup', api, { id: 'abc', ref: 'abc' }, { cursor: 'later' }))).reason,
        'rejected',
      )
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('addresses edits and native replies rather than posting a new root comment', () =>
    Effect.gen(function* () {
      const issue = { id: 'i', ref: 'a/b#12' }
      const linear = yield* issueCommentRequest('linear', issue, 'Reply', { parent: 'root' })
      assert.deepStrictEqual(linear.variables, { input: { issueId: 'i', body: 'Reply', parentId: 'root' } })
      const edit = yield* issueCommentRequest('github', issue, 'Edited', { id: '42' })
      assert.deepStrictEqual(edit, { method: 'PATCH', path: '/repos/a/b/issues/comments/42', body: { body: 'Edited' } })
      assert.strictEqual((yield* Effect.flip(issueCommentRequest('github', issue, 'Reply', { parent: '42' }))).reason, 'rejected')
      assert.deepStrictEqual(yield* issueCommentRequest('gitlab', issue, 'Reply', { parent: 'thread-id' }), {
        method: 'POST',
        path: '/projects/a%2Fb/issues/12/discussions/thread-id/notes',
        body: { body: 'Reply' },
      })
      const jira = yield* issueCommentRequest('jira_cloud', { id: 'i', ref: 'DEV-1' }, '**Edited**', { id: '42' })
      assert.strictEqual(jira.path, '/issue/DEV-1/comment/42')
      assert.strictEqual(
        (yield* issueCommentRequest('trello', { id: 'card', ref: 'card' }, 'Edited', { id: 'c' })).path,
        '/cards/card/actions/c/comments',
      )
      assert.deepStrictEqual(yield* issueCommentRequest('clickup', { id: 'abc', ref: 'abc' }, 'Edited', { id: '90' }), {
        method: 'PUT',
        path: '/comment/90',
        body: { comment_text: 'Edited' },
      })
    }),
  )

  it.effect('reads a first page where none is named, and says where a discussion ends', () =>
    Effect.gen(function* () {
      const issue = { id: 'i', ref: 'a/b#12' }
      const github = at('github', 'https://api.github.com', [
        ['GET', 'https://api.github.com/repos/a/b/issues/12/comments?per_page=50&page=1', { json: [{ id: 3 }] }],
      ])
      assert.deepStrictEqual(yield* readIssueDiscussion('github', github.api, issue), { comments: [{ id: 3 }], next: null })
      // A note that isn't in a thread has none to reply in.
      const gitlab = at('gitlab', 'https://gitlab.com/api/v4', [
        [
          'GET',
          'https://gitlab.com/api/v4/projects/a%2Fb/issues/12/discussions?per_page=50&page=1',
          { json: [{ id: 'alone', individual_note: true, notes: [{ id: 3 }] }] },
        ],
      ])
      assert.deepStrictEqual(yield* readIssueDiscussion('gitlab', gitlab.api, issue), { comments: [{ id: 3, threadId: null }], next: null })
      const linear = at('linear', 'https://api.linear.app', [
        [
          'POST',
          'https://api.linear.app/graphql',
          { json: { data: { issue: { comments: { nodes: [{ id: 'c' }], pageInfo: { hasNextPage: false, endCursor: 'end' } } } } } },
        ],
      ])
      assert.isNull((yield* readIssueDiscussion('linear', linear.api, issue)).next)
      const trello = at('trello', 'https://api.trello.com/1', [
        ['GET', 'https://api.trello.com/1/cards/i/actions?filter=commentCard&limit=50&memberCreator=true', { json: [{ id: 'a' }] }],
      ])
      assert.isNull((yield* readIssueDiscussion('trello', trello.api, issue)).next)
    }),
  )

  it.effect('leaves Data Center’s wiki text and a Cloud body that isn’t a document as they are', () =>
    Effect.gen(function* () {
      const url = (version: string) => `https://jira.test/rest/api/${version}/issue/DEV-1/comment?orderBy=created&startAt=0&maxResults=50`
      const comments = [{ id: 'c', body: '*Full* text' }]
      const { api } = at('jira_dc', 'https://jira.test/rest/api/2', [['GET', url('2'), { json: { startAt: 0, total: 1, comments } }]])
      assert.deepStrictEqual(yield* readIssueDiscussion('jira_dc', api, { id: 'i', ref: 'DEV-1' }), { comments, next: null })
      const cloud = at('jira_cloud', 'https://jira.test/rest/api/3', [['GET', url('3'), { json: { startAt: 0, total: 1, comments } }]])
      assert.deepStrictEqual((yield* readIssueDiscussion('jira_cloud', cloud.api, { id: 'i', ref: 'DEV-1' })).comments, comments)
    }),
  )

  it.effect('says what of a discussion it can’t read', () =>
    Effect.gen(function* () {
      const jira = 'https://jira.test/rest/api/3'
      const { api } = at('jira_cloud', jira, [
        [
          'GET',
          `${jira}/issue/DEV-1/comment?orderBy=created&startAt=0&maxResults=50`,
          { json: { startAt: 0, total: 3, comments: [] } },
        ],
        ['GET', `${jira}/issue/DEV-2/comment?orderBy=created&startAt=0&maxResults=50`, { json: { comments: 'none' } }],
      ])
      const empty = yield* Effect.flip(readIssueDiscussion('jira_cloud', api, { id: 'i', ref: 'DEV-1' }))
      assert.include(empty.message, 'before its reported end')
      const strange = yield* Effect.flip(readIssueDiscussion('jira_cloud', api, { id: 'i', ref: 'DEV-2' }))
      assert.include(strange.message, 'an invalid discussion page')
      const github = at('github', 'https://api.github.com', [])
      const nowhere = yield* Effect.flip(readIssueDiscussion('github', github.api, { id: 'i', ref: 'DEV-1' }))
      assert.include(nowhere.message, 'needs its repository and number')
      const bitbucket = at('bitbucket_cloud', 'https://api.bitbucket.org/2.0', [])
      const none = yield* Effect.flip(readIssueDiscussion('bitbucket_cloud', bitbucket.api, { id: 'i', ref: 'a/b#1' }))
      assert.include(none.message, 'no issue discussion API')
      assert.lengthOf([...github.sent, ...bitbucket.sent], 0)
    }),
  )

  it.effect('edits a comment where each tracker keeps it, in the text it writes', () =>
    Effect.gen(function* () {
      const issue = { id: 'i', ref: 'a/b#12' }
      const linear = yield* issueCommentRequest('linear', issue, 'Said')
      assert.deepStrictEqual(linear.variables, { input: { issueId: 'i', body: 'Said' } })
      assert.deepStrictEqual((yield* issueCommentRequest('linear', issue, 'Edited', { id: 'c' })).variables, {
        id: 'c',
        input: { body: 'Edited' },
      })
      assert.deepStrictEqual(yield* issueCommentRequest('gitlab', issue, 'Edited', { id: '42' }), {
        method: 'PUT',
        path: '/projects/a%2Fb/issues/12/notes/42',
        body: { body: 'Edited' },
      })
      assert.deepStrictEqual(yield* issueCommentRequest('jira_dc', { id: 'i', ref: 'DEV-1' }, '**Edited**', { id: '42' }), {
        method: 'PUT',
        path: '/issue/DEV-1/comment/42',
        body: { body: '*Edited*' },
      })
      assert.include((yield* Effect.flip(issueCommentRequest('github', issue, 'Edited'))).message, 'by its ID')
      const none = yield* Effect.flip(issueCommentRequest('bitbucket_cloud', issue, 'Edited', { id: '1' }))
      assert.include(none.message, 'no issue comment API')
    }),
  )
})
