import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import * as plainHttp from '../../src/http/http'
import * as plainReviews from '../../src/codeHosts/hostReviews'
import { ConnectorFailed } from '../../src/http/errors'
import { stubFetch, type Route } from '../stub'
import { makeHttp, postHostReview, reviewCommitMatches } from '../held'

const head = 'a'.repeat(40)
const baseSha = 'b'.repeat(40)
const fixtures = [
  {
    product: 'gitlab' as const,
    base: 'https://gitlab.test/api/v4/projects/1/merge_requests/2',
    head: { sha: head, author: { id: 1 }, diff_refs: { base_sha: baseSha, start_sha: 'c'.repeat(40), head_sha: head } },
    author: '1',
  },
  {
    product: 'bitbucket_cloud' as const,
    base: 'https://api.bitbucket.org/2.0/repositories/a/b/pullrequests/2',
    head: { source: { commit: { hash: head } }, destination: { commit: { hash: baseSha } }, author: { uuid: '{author}' } },
    author: '{author}',
  },
  {
    product: 'bitbucket_dc' as const,
    base: 'https://bb.test/rest/api/latest/projects/A/repos/b/pull-requests/2',
    head: { fromRef: { latestCommit: head }, toRef: { latestCommit: baseSha }, author: { user: { id: 1 } } },
    author: '1',
  },
] as const
const me = Effect.succeed({ id: 'reviewer', login: 'reviewer', name: 'Reviewer' })
const drafts = `${fixtures[0].base}/draft_notes`
const bulkPublish = `${drafts}/bulk_publish`
const gitLabNoteRoutes = (): ReadonlyArray<Route> => {
  const pending: Array<{ id: number }> = []
  return [
    ['GET', drafts, () => ({ json: pending })],
    [
      'POST',
      drafts,
      () => {
        const draft = { id: 7 + pending.length }
        pending.push(draft)
        return { status: 201, json: draft }
      },
    ],
    [
      'POST',
      bulkPublish,
      () => {
        pending.length = 0
        return { status: 204 }
      },
    ],
  ]
}
/** One nothing keeps for the Rust: its calls are answered by the test's own hand. */
const plainly = (product: (typeof fixtures)[number]['product'], routes: ReadonlyArray<Route>) => {
  const stub = stubFetch(routes)
  return { ...stub, http: plainHttp.makeHttp({ product, fetch: stub.fetch, authorization: Effect.succeed('Bearer test-token') }) }
}
const client = (product: (typeof fixtures)[number]['product'], routes: ReadonlyArray<Route>) => {
  const stub = stubFetch(routes)
  return { ...stub, http: makeHttp({ product, fetch: stub.fetch, authorization: Effect.succeed('Bearer test-token') }) }
}

describe('posting reviews on GitLab and Bitbucket', () => {
  for (const fixture of [fixtures[1], fixtures[2]])
    it.effect(`requests changes through ${fixture.product}'s native verdict endpoint`, () =>
      Effect.gen(function* () {
        const path = fixture.product === 'bitbucket_dc' ? `${fixture.base}/participants/reviewer` : `${fixture.base}/request-changes`
        const { http, sent } = client(fixture.product, [
          ['GET', fixture.base, { json: fixture.head }],
          [fixture.product === 'bitbucket_dc' ? 'PUT' : 'POST', path, { json: {} }],
        ])
        yield* postHostReview(fixture.product, http, fixture.base, { event: 'request_changes', body: '', commit: head, comments: [] }, me)
        assert.deepStrictEqual(
          sent.find((one) => one.url === path)?.body,
          fixture.product === 'bitbucket_dc' ? { status: 'NEEDS_WORK', lastReviewedCommit: head } : {},
        )
      }),
    )
  for (const fixture of fixtures) {
    it.effect(`posts a summary and a commit-bound approval on ${fixture.product}`, () =>
      Effect.gen(function* () {
        const verdict = fixture.product === 'bitbucket_dc' ? `${fixture.base}/participants/reviewer` : `${fixture.base}/approve`
        const { http, sent } = client(fixture.product, [
          ['GET', fixture.base, { json: fixture.head }],
          ...(fixture.product === 'gitlab' ? gitLabNoteRoutes() : ([['POST', `${fixture.base}/comments`, { json: { id: 7 } }]] as const)),
          [fixture.product === 'bitbucket_dc' ? 'PUT' : 'POST', verdict, { json: {} }],
        ])
        assert.deepStrictEqual(
          yield* postHostReview(
            fixture.product,
            http,
            fixture.base,
            { event: 'approve', body: 'Reviewed', commit: head, comments: [] },
            me,
          ),
          { id: fixture.product === 'gitlab' ? `${head}:approve` : '7', url: null },
        )
        const posted = sent.find((one) => one.url === verdict)
        assert.deepStrictEqual(
          posted?.body,
          fixture.product === 'gitlab'
            ? { sha: head }
            : fixture.product === 'bitbucket_dc'
              ? { status: 'APPROVED', lastReviewedCommit: head }
              : {},
        )
      }),
    )
    it.effect(`refuses a moved head and self-approval before any writes on ${fixture.product}`, () =>
      Effect.gen(function* () {
        const { http, sent } = client(fixture.product, [['GET', fixture.base, { json: fixture.head }]])
        const review = { event: 'approve' as const, body: 'Reviewed', commit: head, comments: [] }
        assert.match(
          (yield* Effect.flip(postHostReview(fixture.product, http, fixture.base, { ...review, commit: baseSha }, me))).message,
          /head moved/,
        )
        assert.match(
          (yield* Effect.flip(
            postHostReview(
              fixture.product,
              http,
              fixture.base,
              review,
              Effect.succeed({ id: fixture.author, login: 'author', name: null }),
            ),
          )).message,
          /own change/,
        )
        assert.isTrue(sent.every((one) => one.method === 'GET'))
      }),
    )
  }
  it.effect('publishes GitLab’s summary and anchored comments together as a review', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        [
          'GET',
          `${f.base}/diffs?per_page=100&page=1`,
          { json: [{ old_path: 'old.ts', new_path: 'new.ts', diff: '@@ -8,2 +8,3 @@\n context\n+new\n rest' }] },
        ],
        ...gitLabNoteRoutes(),
      ])
      yield* postHostReview(
        'gitlab',
        http,
        f.base,
        {
          event: 'comment',
          body: 'Review summary',
          commit: head,
          comments: [
            { path: 'new.ts', line: 8, body: 'Context' },
            { path: 'new.ts', line: 9, body: 'New line' },
          ],
        },
        me,
      )
      const writes = sent.filter((one) => one.method === 'POST')
      assert.deepStrictEqual(
        writes.map(({ url }) => url),
        [drafts, drafts, drafts, bulkPublish],
      )
      assert.deepInclude(writes[0]?.body, {
        note: 'Context',
        position: {
          position_type: 'text',
          base_sha: baseSha,
          start_sha: 'c'.repeat(40),
          head_sha: head,
          old_path: 'old.ts',
          new_path: 'new.ts',
          new_line: 8,
          old_line: 8,
        },
      })
      assert.deepInclude(writes[1]?.body, {
        note: 'New line',
        position: {
          position_type: 'text',
          base_sha: baseSha,
          start_sha: 'c'.repeat(40),
          head_sha: head,
          old_path: 'old.ts',
          new_path: 'new.ts',
          new_line: 9,
        },
      })
      assert.deepStrictEqual(writes[2]?.body, { note: 'Review summary' })
    }),
  )
  it.effect('uses GitLab’s native request-changes mutation and treats a later failure as a partial review', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ...gitLabNoteRoutes(),
        ['POST', 'https://gitlab.test/api/graphql', { json: { data: { mergeRequestRequestChanges: { errors: [] } } } }],
        ['POST', `${f.base}/approve`, { status: 403, json: { message: 'Forbidden' } }],
      ])
      const review = { event: 'request_changes' as const, body: 'Fix retries', commit: head, comments: [] }
      yield* postHostReview('gitlab', http, f.base, review, me, { url: 'https://gitlab.test/api/graphql', project: 'a/b', number: 2 })
      assert.deepInclude(sent.find((one) => one.url.endsWith('/graphql'))?.body, { variables: { path: 'a/b', iid: '2' } })
      const partial = yield* Effect.flip(postHostReview('gitlab', http, f.base, { ...review, event: 'approve' }, me))
      assert.strictEqual(partial.reason, 'invalid_response')
      assert.include(partial.message, 'do not repeat')
    }),
  )
  it.effect('refuses an invalid GitLab line before posting any part of a review', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['GET', `${f.base}/diffs?per_page=100&page=1`, { json: [] }],
      ])
      yield* Effect.flip(
        postHostReview(
          'gitlab',
          http,
          f.base,
          { event: 'approve', body: 'Reviewed', commit: head, comments: [{ path: 'absent', line: 1, body: 'No' }] },
          me,
        ),
      )
      assert.isTrue(sent.every((one) => one.method === 'GET'))
    }),
  )
  it.effect('leaves existing GitLab drafts alone and refuses before creating any notes', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['GET', drafts, { json: [{ id: 41 }] }],
      ])
      const error = yield* Effect.flip(
        postHostReview('gitlab', http, f.base, { event: 'comment', body: 'Review', commit: head, comments: [] }, me),
      )
      assert.strictEqual(error.reason, 'rejected')
      assert.include(error.message, 'unpublished notes')
      assert.isTrue(sent.every(({ method }) => method === 'GET'))
    }),
  )
  it.effect('cleans up only its own draft when a separate GitLab draft appears before publishing', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      let pending: ReadonlyArray<{ id: number }> = []
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['GET', drafts, () => ({ json: pending })],
        [
          'POST',
          drafts,
          () => {
            pending = [{ id: 7 }, { id: 41 }]
            return { status: 201, json: { id: 7 } }
          },
        ],
        ['DELETE', `${drafts}/7`, { status: 204 }],
      ])
      const error = yield* Effect.flip(
        postHostReview('gitlab', http, f.base, { event: 'comment', body: 'Review', commit: head, comments: [] }, me),
      )
      assert.strictEqual(error.reason, 'rejected')
      assert.deepStrictEqual(
        sent.filter(({ method }) => method !== 'GET').map(({ method, url }) => [method, url]),
        [
          ['POST', drafts],
          ['DELETE', `${drafts}/7`],
        ],
      )
    }),
  )
  it.effect('leaves GitLab drafts intact when bulk publishing may still be in progress', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['POST', bulkPublish, { status: 503 }],
        ...gitLabNoteRoutes(),
      ])
      const error = yield* Effect.flip(
        postHostReview('gitlab', http, f.base, { event: 'approve', body: 'Review', commit: head, comments: [] }, me),
      )
      assert.strictEqual(error.reason, 'unreachable')
      assert.deepStrictEqual(
        sent.filter(({ method }) => method !== 'GET').map(({ method, url }) => [method, url]),
        [
          ['POST', drafts],
          ['POST', bulkPublish],
        ],
      )
    }),
  )
  it.effect('says part of a review was posted where a write’s answer was too large to read, and not where a read’s was', () =>
    Effect.gen(function* () {
      for (const f of fixtures) {
        const failing = (tooLarge: (method: string, url: string) => boolean) => {
          const { http } = plainly(f.product, [
            ['GET', f.base, { json: f.head }],
            ...(f.product === 'gitlab' ? gitLabNoteRoutes() : []),
            ['DELETE', /draft_notes/, { status: 204 }],
            ['POST', /comments$/, { json: { id: 7 } }],
          ])
          const limited: Pick<typeof http, 'json'> = {
            json: (schema, method, url, body) =>
              tooLarge(method, url)
                ? Effect.fail(new ConnectorFailed({ product: f.product, reason: 'invalid_response', message: 'Too large.', sizeLimit: 9 }))
                : http.json(schema, method, url, body),
          }
          const review = { event: 'comment', body: 'Review', commit: head, comments: [] } as const
          return Effect.flip(plainReviews.postHostReview(f.product, limited, f.base, review, me))
        }
        const unread = yield* failing((method) => method === 'GET')
        assert.deepStrictEqual([unread.message, unread.sizeLimit], ['Too large.', 9])
        const unsure = yield* failing((method, url) => method === 'POST' && url !== drafts)
        assert.include(unsure.message, 'Part of this review was posted')
      }
      // Its drafts are staged, and its change then can't be read: they are taken back, and none of it was posted.
      const f = fixtures[0]
      let reads = 0
      const { http, sent } = plainly('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['DELETE', /draft_notes/, { status: 204 }],
        ...gitLabNoteRoutes(),
      ])
      const later: Pick<typeof http, 'json'> = {
        json: (schema, method, url, body) =>
          url === f.base && ++reads === 2
            ? Effect.fail(new ConnectorFailed({ product: 'gitlab', reason: 'invalid_response', message: 'Too large.', sizeLimit: 9 }))
            : http.json(schema, method, url, body),
      }
      const review = { event: 'comment', body: 'Review', commit: head, comments: [] } as const
      const unread = yield* Effect.flip(plainReviews.postHostReview('gitlab', later, f.base, review, me))
      assert.strictEqual(unread.message, 'Too large.')
      assert.strictEqual(sent.at(-1)?.method, 'DELETE')
    }),
  )
  it.effect('treats a GitLab draft that disappeared before publishing as possibly already posted', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['GET', drafts, { json: [] }],
        ['POST', drafts, { status: 201, json: { id: 7 } }],
        ['DELETE', `${drafts}/7`, { status: 404 }],
      ])
      const error = yield* Effect.flip(
        postHostReview('gitlab', http, f.base, { event: 'comment', body: 'Review', commit: head, comments: [] }, me),
      )
      assert.strictEqual(error.reason, 'invalid_response')
      assert.isFalse(sent.some(({ url }) => url === bulkPublish))
    }),
  )
  it.effect('uses Data Center’s diff segments for the line’s actual anchor type', () =>
    Effect.gen(function* () {
      const f = fixtures[2]
      const { http, sent } = client('bitbucket_dc', [
        ['GET', f.base, { json: f.head }],
        [
          'GET',
          `${f.base}/diff/new.ts?withComments=false`,
          {
            json: { diffs: [{ source: { toString: 'old.ts' }, hunks: [{ segments: [{ type: 'ADDED', lines: [{ destination: 9 }] }] }] }] },
          },
        ],
        ['POST', `${f.base}/comments`, { json: { id: 8 } }],
      ])
      yield* postHostReview(
        'bitbucket_dc',
        http,
        f.base,
        { event: 'comment', body: '', commit: head, comments: [{ path: 'new.ts', line: 9, body: 'Changed' }] },
        me,
      )
      assert.deepInclude(sent.find((one) => one.method === 'POST')?.body, {
        anchor: {
          diffType: 'EFFECTIVE',
          fileType: 'TO',
          lineType: 'ADDED',
          fromHash: baseSha,
          toHash: head,
          path: 'new.ts',
          srcPath: 'old.ts',
          line: 9,
        },
      })
    }),
  )
  it.effect('does not approve a head that moved after a comment was posted', () =>
    Effect.gen(function* () {
      const f = fixtures[1]
      let reads = 0
      const { http, sent } = client('bitbucket_cloud', [
        ['GET', f.base, () => ({ json: { ...f.head, source: { commit: { hash: ++reads <= 2 ? head : baseSha } } } })],
        ['POST', `${f.base}/comments`, { json: { id: 7 } }],
      ])
      const failed = yield* Effect.flip(
        postHostReview('bitbucket_cloud', http, f.base, { event: 'approve', body: 'Reviewed', commit: head, comments: [] }, me),
      )
      assert.strictEqual(failed.reason, 'invalid_response')
      assert.isFalse(sent.some((one) => one.url.endsWith('/approve')))
    }),
  )
  it.effect('matches a full reviewed commit against an abbreviated provider hash, never an unrelated or short user value', () =>
    Effect.sync(() => {
      assert.isTrue(reviewCommitMatches(head, head.slice(0, 12)))
      assert.isFalse(reviewCommitMatches(head, baseSha.slice(0, 12)))
      assert.isFalse(reviewCommitMatches(head.slice(0, 7), head.slice(0, 12)))
    }),
  )

  it.effect('refuses a review with nothing in it, or of no line of a file, before posting anything', () =>
    Effect.gen(function* () {
      const f = fixtures[1]
      const { http, sent } = client('bitbucket_cloud', [['GET', f.base, { json: f.head }]])
      const refused = (path?: string, line = 1) => {
        const comments = path === undefined ? [] : [{ path, line, body: 'Said' }]
        const review = { event: 'comment', body: ' ', commit: null, comments } as const
        return Effect.map(Effect.flip(postHostReview('bitbucket_cloud', http, f.base, review, me)), (error) => error.message)
      }
      assert.include(yield* refused(), 'needs a summary or inline comments')
      for (const path of ['', '/etc/a', 'a\\b', 'a/../b', './a']) assert.include(yield* refused(path), 'without traversal')
      assert.include(yield* refused('a.ts', 0), 'must be positive integers')
      assert.isTrue(sent.every(({ method }) => method === 'GET'))
    }),
  )
  it.effect('reads GitLab’s diffs page after page for the old line a comment’s line was, past a line taken out', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const other = { old_path: 'o', new_path: 'o', diff: '' }
      const diff = 'diff --git a/old.ts b/new.ts\n@@ -1,3 +1,3 @@\n-gone\n+came\n kept\n last'
      const { http, sent } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        ['GET', `${f.base}/diffs?per_page=100&page=1`, { json: Array.from({ length: 100 }, () => other) }],
        ['GET', `${f.base}/diffs?per_page=100&page=2`, { json: [{ old_path: 'old.ts', new_path: 'new.ts', diff }] }],
        ...gitLabNoteRoutes(),
      ])
      const review = (line: number) =>
        ({ event: 'comment', body: '', commit: head, comments: [{ path: 'new.ts', line, body: 'On it' }] }) as const
      yield* postHostReview('gitlab', http, f.base, review(3), me)
      assert.nestedInclude(sent.find((one) => one.url === drafts && one.method === 'POST')?.body as object, {
        'position.new_line': 3,
        'position.old_line': 3,
        'position.old_path': 'old.ts',
      })
      const outside = yield* Effect.flip(postHostReview('gitlab', http, f.base, review(9), me))
      assert.include(outside.message, 'outside the current diff: new.ts:9')
    }),
  )
  it.effect('waits for GitLab’s diff of the head, and posts nothing where the head or the diff moved meanwhile', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const refs = f.head.diff_refs
      const posting = (heads: ReadonlyArray<unknown>) => {
        let read = 0
        const { http, sent } = client('gitlab', [
          ['GET', f.base, () => ({ json: heads[Math.min(read++, heads.length - 1)] })],
          ['GET', `${f.base}/diffs?per_page=100&page=1`, { json: [{ old_path: 'a', new_path: 'a', diff: '@@ -0,0 +1 @@\n+a' }] }],
          ['DELETE', `${drafts}/7`, { status: 204 }],
          ...gitLabNoteRoutes(),
        ])
        const review = { event: 'comment', body: '', commit: head, comments: [{ path: 'a', line: 1, body: 'Said' }] } as const
        return Effect.map(Effect.flip(postHostReview('gitlab', http, f.base, review, me)), (error) => {
          assert.isFalse(sent.some((one) => one.url === bulkPublish))
          return error.message
        })
      }
      assert.include(yield* posting([{ ...f.head, diff_refs: { ...refs, head_sha: baseSha } }]), 'still preparing the diff')
      assert.include(yield* posting([f.head, { ...f.head, sha: baseSha }]), 'The head moved while preparing the review')
      assert.include(yield* posting([f.head, { ...f.head, diff_refs: { ...refs, start_sha: head } }]), 'The diff changed while preparing')
    }),
  )
  it.effect('refuses a line outside Data Center’s diff, or in one of another head, and names a file the diff doesn’t', () =>
    Effect.gen(function* () {
      const f = fixtures[2]
      const posting = (diff: object, type = 'CONTEXT') => {
        const { http, sent } = client('bitbucket_dc', [
          ['GET', f.base, { json: f.head }],
          [
            'GET',
            `${f.base}/diff/src/a%20b.ts?withComments=false`,
            { json: { ...diff, diffs: [{ hunks: [{ segments: [{ type, lines: [{}, { destination: 9 }] }] }] }] } },
          ],
          ['POST', `${f.base}/comments`, { json: { id: 'eight' } }],
        ])
        const review = { event: 'comment', body: 'Read', commit: head, comments: [{ path: 'src/a b.ts', line: 9, body: 'Said' }] } as const
        return { posted: postHostReview('bitbucket_dc', http, f.base, review, me), sent }
      }
      assert.include((yield* Effect.flip(posting({}, 'REMOVED').posted)).message, 'outside the current diff: src/a b.ts:9')
      assert.include((yield* Effect.flip(posting({ toHash: baseSha }).posted)).message, 'The diff head moved')
      const { posted, sent } = posting({ fromHash: 'c'.repeat(40), toHash: head })
      assert.deepStrictEqual(yield* posted, { id: 'eight', url: null })
      assert.nestedInclude(sent.find((one) => one.method === 'POST')?.body as object, {
        'anchor.fromHash': 'c'.repeat(40),
        'anchor.srcPath': 'src/a b.ts',
        'anchor.lineType': 'CONTEXT',
      })
    }),
  )
  it.effect('says where GitLab refuses to ask for changes, or has no way to, and where the head moved as the verdict went', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const review = { event: 'request_changes', body: '', commit: head, comments: [] } as const
      const { http } = client('gitlab', [
        ['GET', f.base, { json: f.head }],
        [
          'POST',
          'https://gitlab.test/api/graphql',
          { json: { data: { mergeRequestRequestChanges: { errors: ['Not a reviewer', 'Not open'] } } } },
        ],
      ])
      assert.include((yield* Effect.flip(postHostReview('gitlab', http, f.base, review, me))).message, 'needs its GraphQL review operation')
      const graphql = { url: 'https://gitlab.test/api/graphql', project: 'a/b', number: 2 }
      const refused = yield* Effect.flip(postHostReview('gitlab', http, f.base, review, me, graphql))
      assert.strictEqual(refused.message, 'Not a reviewer; Not open')

      const cloud = fixtures[1]
      let approved = false
      const moving = client('bitbucket_cloud', [
        ['GET', cloud.base, () => ({ json: approved ? { ...cloud.head, source: { commit: { hash: baseSha } } } : cloud.head })],
        ['POST', `${cloud.base}/approve`, () => ((approved = true), { json: {} })],
      ])
      const moved = yield* Effect.flip(postHostReview('bitbucket_cloud', moving.http, cloud.base, { ...review, event: 'approve' }, me))
      assert.include(moved.message, 'its outcome needs checking')
      assert.include(moved.message, 'Part of this review was posted')
    }),
  )
  it.effect('posts one review of a merge request at a time', () =>
    Effect.gen(function* () {
      const f = fixtures[0]
      const { fetch } = stubFetch([['GET', f.base, { json: f.head }], ...gitLabNoteRoutes()])
      // Two at once are no vector, which keeps one call at a time: the Rust's own test holds it.
      const http = plainHttp.makeHttp({ product: 'gitlab', fetch, authorization: Effect.succeed('Bearer test-token') })
      const post = plainReviews.postHostReview('gitlab', http, f.base, { event: 'comment', body: 'Review', commit: head, comments: [] }, me)
      const again = yield* Effect.all([post, Effect.flip(post)], { concurrency: 2 })
      assert.include(again[1].message, 'Another review of this merge request is being posted')
    }),
  )
})
