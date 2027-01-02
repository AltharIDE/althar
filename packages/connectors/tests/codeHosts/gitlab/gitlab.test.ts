import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { TestClock } from 'effect/testing'

import { mergesOf } from '../../../src/codeHosts/gitlab/gitlab'
import type { ChangeRequest, Issue, IssueQuery, Repository, StatusCategory } from '../../../src/model/model'
import { type Route, stubFetch } from '../../stub'
import { issueParamsOf, issueStatesOf, jobState, makeGitLab, readyTitle, verdictOf } from '../../held'

const API = 'https://gitlab.com/api/v4'
const PROJECT = `${API}/projects/34675721`
const repository: Repository = {
  id: '34675721',
  path: ['meridian', 'payments', 'api'],
  defaultBranch: 'main',
  webUrl: 'https://gitlab.com/meridian/payments/api',
  canPush: true,
  merges: ['squash', 'merge'],
}

const gitlab = (routes: ReadonlyArray<Route>, token = 'glpat-t') => {
  const { fetch, sent } = stubFetch(routes)
  return {
    host: makeGitLab({ fetch, apiUrl: `${API}/`, webUrl: 'https://gitlab.com/', credential: Effect.succeed({ kind: 'bearer', token }) }),
    sent,
  }
}

const user = (id: number, username: string, overrides: Record<string, unknown> = {}) => ({
  id,
  username,
  public_email: '',
  name: username === 'you' ? 'You Person' : username,
  state: 'active',
  locked: false,
  avatar_url: `https://gitlab.com/uploads/-/system/user/avatar/${id}/avatar.png`,
  web_url: `https://gitlab.com/${username}`,
  ...overrides,
})

// Trimmed from gitlab.com's answer for gitlab-org/cli!4015, renamed.
const request = (overrides: Record<string, unknown> = {}) => ({
  id: 544266512,
  iid: 12,
  project_id: 34675721,
  title: 'Draft: Rate-limit refunds',
  description: 'Refunds skip the limiter.',
  state: 'opened',
  created_at: '2026-10-07T06:22:22.583Z',
  updated_at: '2026-10-07T16:41:00.548Z',
  target_branch: 'main',
  source_branch: 'althar/mer-231',
  user_notes_count: 0,
  author: user(5, 'you', { bot: false }),
  draft: true,
  work_in_progress: true,
  sha: 'a4f0330b1b8cfb0a3392696524005025d3342099',
  web_url: 'https://gitlab.com/meridian/payments/api/-/merge_requests/12',
  references: { short: '!12', relative: '!12', full: 'meridian/payments/api!12' },
  detailed_merge_status: 'mergeable',
  has_conflicts: false,
  ...overrides,
})

const change: ChangeRequest = {
  id: '544266512',
  number: 12,
  title: 'Rate-limit refunds',
  body: '',
  url: 'https://gitlab.com/meridian/payments/api/-/merge_requests/12',
  state: 'open',
  draft: true,
  source: 'althar/mer-231',
  target: 'main',
  headSha: 'a4f0330b',
  author: null,
  additions: null,
  deletions: null,
  changedFiles: null,
  updatedAt: '',
}

// Trimmed from gitlab.com's jobs for a gitlab-org/cli pipeline.
const job = (id: number, name: string, status: string, overrides: Record<string, unknown> = {}) => ({
  id,
  name,
  stage: 'test',
  status,
  allow_failure: false,
  web_url: `https://gitlab.com/meridian/payments/api/-/jobs/${id}`,
  failure_reason: null,
  ...overrides,
})

const note = (id: number, author: ReturnType<typeof user>, body: string, at: string, overrides: Record<string, unknown> = {}) => ({
  id,
  type: null,
  body,
  attachment: null,
  author,
  created_at: at,
  updated_at: at,
  system: false,
  noteable_id: 544266512,
  noteable_type: 'MergeRequest',
  project_id: 34675721,
  resolvable: false,
  ...overrides,
})

describe('GitLab as a code host', () => {
  it.effect('says who it is signed in as, with a bearer token', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([['GET', `${API}/user`, { json: user(5, 'you') }]])
      assert.deepStrictEqual(yield* host.account, { id: '5', login: 'you', name: 'You Person' })
      assert.strictEqual(sent[0]?.headers.authorization, 'Bearer glpat-t')
      assert.deepStrictEqual(host.words, { noun: 'merge request', short: 'MR', prefix: '!' })
    }),
  )

  it.effect('reads a merge request for review and refuses self-approval before posting', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'GET',
          `${PROJECT}/merge_requests/12`,
          {
            json: request({
              source_project_id: 34675721,
              target_project_id: 34675721,
              diff_refs: { base_sha: 'base', start_sha: 'start', head_sha: 'head' },
            }),
          },
        ],
        ['GET', `${PROJECT}/members/all/5`, { json: { access_level: 30 } }],
        ['GET', `${API}/user`, { json: user(5, 'you') }],
      ])
      assert.isTrue(host.capabilities.reviews)
      assert.deepInclude(yield* host.changeToReview(repository, 12), { member: true, fork: null, baseSha: 'start' })
      const posted = yield* Effect.flip(host.postReview(repository, 12, { event: 'approve', body: 'b', commit: null, comments: [] }))
      assert.strictEqual(posted.reason, 'rejected')
      assert.isTrue(sent.every((one) => one.method === 'GET'))
    }),
  )

  it.effect('reads a project in nested groups, whether the account may push, and how it merges', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/projects/meridian%2Fpayments%2Fapi`,
          {
            json: {
              id: 34675721,
              path_with_namespace: 'meridian/payments/api',
              default_branch: 'trunk',
              web_url: 'https://gitlab.com/meridian/payments/api',
              visibility: 'private',
              merge_method: 'merge',
              squash_option: 'default_off',
              permissions: { project_access: null, group_access: { access_level: 30, notification_level: 3 } },
            },
          },
        ],
        // Trimmed from gitlab.com's answer for gitlab-org/cli, read without signing in: no settings, no permissions.
        [
          'GET',
          `${API}/projects/gitlab-org%2Fcli`,
          {
            json: {
              id: 34675721,
              path_with_namespace: 'gitlab-org/cli',
              default_branch: 'main',
              web_url: 'https://gitlab.com/gitlab-org/cli',
              merge_method: null,
              squash_option: null,
              permissions: null,
              visibility: 'public',
            },
          },
        ],
        [
          'GET',
          `${API}/projects/meridian%2Fempty`,
          {
            json: {
              id: 9,
              path_with_namespace: 'meridian/empty',
              default_branch: null,
              web_url: 'https://gitlab.com/meridian/empty',
              permissions: { project_access: { access_level: 20 } },
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.repository(['meridian', 'payments', 'api']), {
        id: '34675721',
        path: ['meridian', 'payments', 'api'],
        defaultBranch: 'trunk',
        webUrl: 'https://gitlab.com/meridian/payments/api',
        canPush: true,
        // Squashing allowed, off by default: the project's own way first.
        merges: ['merge', 'squash'],
        parent: null,
      })
      const outside = yield* host.repository(['gitlab-org', 'cli'])
      assert.deepStrictEqual([outside.canPush, outside.merges], [false, ['merge']])
      const empty = yield* host.repository(['meridian', 'empty'])
      assert.deepStrictEqual([empty.defaultBranch, empty.canPush], ['main', false])
      assert.strictEqual(sent[0]?.url, `${API}/projects/meridian%2Fpayments%2Fapi`)
    }),
  )

  it.effect('says the project a fork was forked from, and that one with none given is no fork', () =>
    Effect.gen(function* () {
      const project = { id: 7, path_with_namespace: 'dana/payments/api', web_url: 'https://gitlab.com/dana/payments/api' }
      const { host } = gitlab([
        [
          'GET',
          `${API}/projects/dana%2Fpayments%2Fapi`,
          { json: { ...project, forked_from_project: { id: 3, path_with_namespace: 'meridian/payments/api' } } },
        ],
        ['GET', `${API}/projects/meridian%2Fpayments%2Fapi`, { json: { ...project, id: 3, path_with_namespace: 'meridian/payments/api' } }],
      ])
      assert.deepStrictEqual((yield* host.repository(['dana', 'payments', 'api'])).parent, { path: ['meridian', 'payments', 'api'] })
      assert.isNull((yield* host.repository(['meridian', 'payments', 'api'])).parent)
    }),
  )

  it.effect('says the addresses to clone a fork’s parent by, as a server under a path of its own writes them', () =>
    Effect.gen(function* () {
      const project = { id: 7, path_with_namespace: 'alice/api', web_url: 'https://git.example.com/gitlab/alice/api' }
      const parent = {
        id: 3,
        path_with_namespace: 'group/api',
        http_url_to_repo: 'https://git.example.com/gitlab/group/api.git',
        ssh_url_to_repo: 'git@git.example.com:group/api.git',
      }
      const { host } = gitlab([['GET', `${API}/projects/alice%2Fapi`, { json: { ...project, forked_from_project: parent } }]])
      assert.deepStrictEqual((yield* host.repository(['alice', 'api'])).parent, {
        path: ['group', 'api'],
        addresses: ['https://git.example.com/gitlab/group/api.git', 'git@git.example.com:group/api.git'],
      })
    }),
  )

  it('merges in the order Althar prefers, as the project allows', () => {
    assert.deepStrictEqual(mergesOf('merge', 'default_on'), ['squash', 'merge'])
    assert.deepStrictEqual(mergesOf('rebase_merge', 'default_off'), ['merge', 'squash'])
    assert.deepStrictEqual(mergesOf('ff', 'default_off'), ['rebase', 'squash'])
    assert.deepStrictEqual(mergesOf('ff', 'never'), ['rebase'])
    assert.deepStrictEqual(mergesOf('merge', 'always'), ['squash'])
    assert.deepStrictEqual(mergesOf(null, null), ['merge'])
  })

  it('takes every draft prefix GitLab knows off a title', () => {
    assert.strictEqual(readyTitle('Draft: Rate-limit refunds'), 'Rate-limit refunds')
    assert.strictEqual(readyTitle('[Draft] (draft) draft - Rate-limit refunds'), 'Rate-limit refunds')
    assert.strictEqual(readyTitle('Drafting the refunds'), 'Drafting the refunds')
  })

  it.effect('opens a draft merge request once, adopting one already open from the branch', () =>
    Effect.gen(function* () {
      let opened = false
      const { host, sent } = gitlab([
        [
          'POST',
          `${PROJECT}/merge_requests`,
          () => {
            if (!opened) {
              opened = true
              return { status: 201, json: request() }
            }
            return { status: 409, json: { message: ['Another open merge request already exists for this source branch: !12'] } }
          },
        ],
        ['GET', `${PROJECT}/merge_requests?state=opened&source_branch=althar%2Fmer-231`, { json: [request()] }],
      ])
      const asked = {
        title: 'Rate-limit refunds',
        body: 'Refunds skip the limiter.',
        source: 'althar/mer-231',
        target: 'main',
        draft: true,
      }
      const first = yield* host.openChange(repository, asked)
      assert.deepStrictEqual(first, {
        id: '544266512',
        number: 12,
        title: 'Rate-limit refunds',
        body: 'Refunds skip the limiter.',
        url: 'https://gitlab.com/meridian/payments/api/-/merge_requests/12',
        state: 'open',
        draft: true,
        source: 'althar/mer-231',
        target: 'main',
        headSha: 'a4f0330b1b8cfb0a3392696524005025d3342099',
        author: { id: '5', login: 'you', name: 'You Person', bot: false },
        additions: null,
        deletions: null,
        changedFiles: null,
        updatedAt: '2026-10-07T16:41:00.548Z',
        conflicts: false,
      })
      assert.deepStrictEqual(sent[0]?.body, {
        source_branch: 'althar/mer-231',
        target_branch: 'main',
        title: 'Draft: Rate-limit refunds',
        description: 'Refunds skip the limiter.',
      })
      assert.strictEqual((yield* host.openChange(repository, asked)).number, 12)
      yield* host.openChange(repository, { ...asked, title: 'Ready now', draft: false })
      assert.deepInclude(sent.at(-2)?.body, { title: 'Ready now' })
    }),
  )

  it.effect('opens one on a fork into the project it was forked from, and tells a fork’s branch from the project’s own', () =>
    Effect.gen(function* () {
      const fork: Repository = { ...repository, id: '99', path: ['you', 'api'], webUrl: 'https://gitlab.com/you/api' }
      const { host, sent } = gitlab([
        ['POST', `${API}/projects/99/merge_requests`, { status: 201, json: request({ source_project_id: 99 }) }],
        [
          'GET',
          `${PROJECT}/merge_requests?state=opened&source_branch=althar%2Fmer-231`,
          { json: [request({ iid: 11, source_project_id: 34675721 }), request({ source_project_id: 99 })] },
        ],
      ])
      const asked = { title: 'Rate-limit refunds', body: '', source: 'althar/mer-231', target: 'main', draft: false, from: fork }
      assert.strictEqual((yield* host.openChange(repository, asked)).number, 12)
      assert.strictEqual((sent[0]?.body as { target_project_id: number } | undefined)?.target_project_id, 34675721)
      assert.strictEqual((yield* host.findChange(repository, 'althar/mer-231', fork))?.number, 12)
      assert.strictEqual((yield* host.findChange(repository, 'althar/mer-231'))?.number, 11)
    }),
  )

  it.effect('finds every merge request open from a fork’s branch, and none of the project’s own of that name', () =>
    Effect.gen(function* () {
      const fork: Repository = { ...repository, id: '99', path: ['you', 'api'], webUrl: 'https://gitlab.com/you/api' }
      const { host } = gitlab([
        [
          'GET',
          `${PROJECT}/merge_requests?state=opened&source_branch=althar%2Fmer-231`,
          {
            json: [
              request({ iid: 11, source_project_id: 34675721 }),
              request({ source_project_id: 99 }),
              request({ iid: 13, source_project_id: 99, target_branch: 'release/0.8' }),
            ],
          },
        ],
      ])
      const found = yield* host.findChanges(repository, 'althar/mer-231', fork)
      assert.deepStrictEqual(
        found.map((change) => [change.number, change.target]),
        [
          [12, 'main'],
          [13, 'release/0.8'],
        ],
      )
      assert.deepStrictEqual(
        (yield* host.findChanges(repository, 'althar/mer-231')).map((change) => change.number),
        [11],
      )
    }),
  )

  it.effect('asks again while GitLab hasn’t yet taken in a branch pushed a moment ago, and opens it once it has', () =>
    Effect.gen(function* () {
      // GitLab's answer for a branch it doesn't know (yet), as it gave it for fnt/wiki's.
      const answers = [
        { status: 400, json: { message: { source_branch: ['does not exist'] } } },
        { status: 400, json: { message: { source_branch: ['does not exist'] } } },
        { status: 201, json: request() },
      ]
      const { host, sent } = gitlab([['POST', `${PROJECT}/merge_requests`, () => answers.shift() ?? { status: 500, json: {} }]])
      const fiber = yield* Effect.forkChild(
        host.openChange(repository, { title: 't', body: '', source: 'althar/mer-231', target: 'main', draft: false }),
      )
      yield* TestClock.adjust('10 seconds')
      assert.strictEqual((yield* Fiber.join(fiber)).number, 12)
      assert.lengthOf(sent, 3)
    }),
  )

  it.effect('says which project hasn’t the branch, once asking again didn’t help', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['POST', `${PROJECT}/merge_requests`, { status: 400, json: { message: { source_branch: ['does not exist'] } } }],
      ])
      const fiber = yield* Effect.forkChild(
        Effect.flip(host.openChange(repository, { title: 't', body: '', source: 'althar/mer-231', target: 'main', draft: false })),
      )
      yield* TestClock.adjust('1 minute')
      const error = yield* Fiber.join(fiber)
      assert.deepInclude(error, { reason: 'rejected', status: 400, message: 'meridian/payments/api has no branch althar/mer-231' })
      assert.lengthOf(sent, 6)
    }),
  )

  it.effect('passes on a refusal it can’t adopt', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        ['POST', `${PROJECT}/merge_requests`, { status: 409, json: { message: ['Another open merge request already exists'] } }],
        ['GET', `${PROJECT}/merge_requests?state=opened&source_branch=x`, { json: [] }],
      ])
      const error = yield* Effect.flip(host.openChange(repository, { title: 't', body: '', source: 'x', target: 'main', draft: false }))
      assert.deepStrictEqual([error.reason, error.status], ['rejected', 409])
      assert.isNull(yield* host.findChange(repository, 'x'))
    }),
  )

  it.effect('says when a merge request conflicts with its target, once GitLab has worked it out', () =>
    Effect.gen(function* () {
      const answers = [
        request({ detailed_merge_status: 'conflict', has_conflicts: true }),
        request({ detailed_merge_status: 'mergeable', has_conflicts: false }),
        // Blocked for another reason, it still says whether it conflicts.
        request({ detailed_merge_status: 'not_approved', has_conflicts: true }),
        // Still checking: what it said before the target moved isn't taken.
        request({ detailed_merge_status: 'checking', has_conflicts: false }),
        request({ detailed_merge_status: undefined, has_conflicts: undefined }),
      ]
      const { host } = gitlab([['GET', `${PROJECT}/merge_requests/12`, () => ({ json: answers.shift() })]])
      assert.isTrue((yield* host.change(repository, 12)).conflicts)
      assert.isFalse((yield* host.change(repository, 12)).conflicts)
      assert.isTrue((yield* host.change(repository, 12)).conflicts)
      assert.notProperty(yield* host.change(repository, 12), 'conflicts')
      assert.notProperty(yield* host.change(repository, 12), 'conflicts')
    }),
  )

  it.effect('reads a merge request, however GitLab says where it stands', () =>
    Effect.gen(function* () {
      const answers = [
        request({ state: 'merged', draft: false, work_in_progress: false, changes_count: '1000+' }),
        request({ state: 'closed', draft: undefined, work_in_progress: false, changes_count: '3' }),
        request({ state: 'locked', draft: undefined, work_in_progress: undefined, sha: null, author: null, description: null }),
      ]
      const { host } = gitlab([['GET', `${PROJECT}/merge_requests/12`, () => ({ json: answers.shift() })]])
      const merged = yield* host.change(repository, 12)
      assert.deepStrictEqual([merged.state, merged.draft, merged.changedFiles], ['merged', false, 1000])
      const closed = yield* host.change(repository, 12)
      assert.deepStrictEqual([closed.state, closed.changedFiles], ['closed', 3])
      const locked = yield* host.change(repository, 12)
      assert.deepStrictEqual([locked.state, locked.draft, locked.headSha, locked.author, locked.body], ['open', false, null, null, ''])
    }),
  )

  it.effect('says the project a merge request’s branch is on: its own, a fork’s, one that is gone, or nothing it wasn’t told', () =>
    Effect.gen(function* () {
      const answers = [
        request({ source_project_id: 34675721, target_project_id: 34675721 }),
        request({ source_project_id: 99, target_project_id: 34675721 }),
        request({ source_project_id: 98, target_project_id: 34675721 }),
        request(),
      ]
      const { host } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, () => ({ json: answers.shift() })],
        ['GET', `${API}/projects/99`, { json: { id: 99, path_with_namespace: 'dana/cli', web_url: 'https://gitlab.com/dana/cli' } }],
        ['GET', `${API}/projects/98`, { status: 404, json: { message: '404 Project Not Found' } }],
      ])
      assert.isNull((yield* host.change(repository, 12)).headRepository)
      assert.deepStrictEqual((yield* host.change(repository, 12)).headRepository, ['dana', 'cli'])
      assert.deepStrictEqual((yield* host.change(repository, 12)).headRepository, [])
      assert.notProperty(yield* host.change(repository, 12), 'headRepository')
    }),
  )

  it.effect('reads GitLab’s maintainer edit setting and its older name', () =>
    Effect.gen(function* () {
      const answers = [request({ allow_collaboration: true }), request({ allow_maintainer_to_push: false }), request()]
      const { host } = gitlab([['GET', `${PROJECT}/merge_requests/12`, () => ({ json: answers.shift() })]])
      assert.isTrue((yield* host.change(repository, 12)).maintainerEdits)
      assert.isFalse((yield* host.change(repository, 12)).maintainerEdits)
      assert.notProperty(yield* host.change(repository, 12), 'maintainerEdits')
    }),
  )

  it.effect('marks a draft ready by taking the prefix off its title as it is now', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        // Renamed on GitLab since Althar last read it.
        ['GET', `${PROJECT}/merge_requests/12`, { json: request({ title: 'Draft: Rate-limit refunds and chargebacks' }) }],
        [
          'PUT',
          `${PROJECT}/merge_requests/12`,
          { json: request({ title: 'Rate-limit refunds and chargebacks', draft: false, work_in_progress: false }) },
        ],
      ])
      const ready = yield* host.markReady(repository, change)
      assert.deepStrictEqual([ready.draft, ready.title], [false, 'Rate-limit refunds and chargebacks'])
      assert.deepStrictEqual(sent[1]?.body, { title: 'Rate-limit refunds and chargebacks' })
    }),
  )

  it.effect('leaves a merge request marked ready on GitLab as it is', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, { json: request({ title: 'Rate-limit refunds', draft: false, work_in_progress: false }) }],
      ])
      assert.isFalse((yield* host.markReady(repository, change)).draft)
      assert.deepStrictEqual(
        sent.map((request) => request.method),
        ['GET'],
      )
    }),
  )

  it.effect('counts a merge request’s lines, asking again only when its head moves', () =>
    Effect.gen(function* () {
      const heads = ['abc', 'abc', 'def', 'ghi']
      const sizes = [
        // gitlab.com's answer for gitlab-org/cli!4015.
        { json: { data: { project: { mergeRequest: { diffStatsSummary: { additions: 125, deletions: 7, fileCount: 2 } } } } } },
        { json: { data: { project: { mergeRequest: { diffStatsSummary: { additions: 130, deletions: 9, fileCount: 3 } } } } } },
        { json: { errors: [{ message: "Field 'diffStatsSummary' doesn't exist on type 'MergeRequest'" }] } },
      ]
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, () => ({ json: request({ sha: heads.shift() }) })],
        ['POST', 'https://gitlab.com/api/graphql', () => sizes.shift() ?? { status: 500 }],
      ])
      const first = yield* host.change(repository, 12)
      assert.deepStrictEqual([first.additions, first.deletions, first.changedFiles], [125, 7, 2])
      assert.deepStrictEqual((yield* host.change(repository, 12)).additions, 125)
      assert.strictEqual(sent.filter((request) => request.method === 'POST').length, 1)
      assert.deepStrictEqual((yield* host.change(repository, 12)).additions, 130)
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, {
        query:
          'query($path: ID!, $iid: String!) { project(fullPath: $path) { mergeRequest(iid: $iid) { diffStatsSummary { additions deletions fileCount } } } }',
        variables: { path: 'meridian/payments/api', iid: '12' },
      })
      // A server that can't say leaves the size unknown.
      const unknown = yield* host.change(repository, 12)
      assert.deepStrictEqual([unknown.additions, unknown.deletions], [null, null])
    }),
  )

  it.effect('closes a merge request unmerged, deletes its branch once closed, and says GitLab’s 401 is an account that may not', () =>
    Effect.gen(function* () {
      let state = 'opened'
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, () => ({ json: request({ state, source_project_id: 34675721 }) })],
        [
          'PUT',
          `${PROJECT}/merge_requests/12`,
          () => {
            state = 'closed'
            return { json: request({ state }) }
          },
        ],
        ['DELETE', `${PROJECT}/repository/branches/althar%2Fmer-231`, { status: 204 }],
      ])
      const closed = yield* host.closeChange(repository, change)
      assert.strictEqual(closed.state, 'closed')
      assert.deepStrictEqual(sent.find((one) => one.method === 'PUT')?.body, { state_event: 'close' })
      yield* host.deleteBranch(repository, closed)
      assert.isTrue(sent.some((one) => one.method === 'DELETE'))
      // Closed already, it is left as it is; a branch already gone is nothing to do.
      const gone = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, { json: request({ state: 'closed' }) }],
        ['DELETE', `${PROJECT}/repository/branches/althar%2Fmer-231`, { status: 404, json: { message: '404 Branch Not Found' } }],
      ])
      assert.strictEqual((yield* gone.host.closeChange(repository, change)).state, 'closed')
      yield* gone.host.deleteBranch(repository, change)
      assert.isFalse(gone.sent.some((one) => one.method === 'PUT'))
      // Open, its branch stays; and an account that may not close it is refused, as forbidden, while its token works.
      const open = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, { json: request() }],
        ['PUT', `${PROJECT}/merge_requests/12`, { status: 401, json: { message: '401 Unauthorized' } }],
        ['GET', `${API}/user`, { json: user(5, 'you') }],
      ])
      assert.deepInclude(yield* Effect.flip(open.host.deleteBranch(repository, change)), {
        reason: 'rejected',
        message: 'MR !12 is still open, so its branch stays.',
      })
      assert.deepInclude(yield* Effect.flip(open.host.closeChange(repository, change)), { reason: 'forbidden', status: 401 })
    }),
  )

  it.effect('gives a merge request another title or description, a draft staying one, and says why it can’t', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, { json: request() }],
        [
          'PUT',
          `${PROJECT}/merge_requests/12`,
          { json: request({ title: 'Draft: The homepage opens on the orrery', description: 'Why it changed.' }) },
        ],
      ])
      const edited = yield* host.editChange(repository, change, { title: 'The homepage opens on the orrery', body: 'Why it changed.' })
      // GitLab's draft is its title's prefix: kept, else the new title would mark it ready. The model's title has none.
      assert.deepStrictEqual(sent.find((one) => one.method === 'PUT')?.body, {
        title: 'Draft: The homepage opens on the orrery',
        description: 'Why it changed.',
      })
      assert.strictEqual(edited.title, 'The homepage opens on the orrery')
      assert.strictEqual(edited.body, 'Why it changed.')
      assert.isTrue(edited.draft)
      // Ready, it stays ready, whatever prefix the title came with.
      const ready = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, { json: request({ title: 'Rate-limit refunds', draft: false, work_in_progress: false }) }],
        ['PUT', `${PROJECT}/merge_requests/12`, { json: request({ title: 'Renamed', draft: false, work_in_progress: false }) }],
      ])
      yield* ready.host.editChange(repository, change, { title: 'Draft: Renamed' })
      assert.deepStrictEqual(ready.sent.find((one) => one.method === 'PUT')?.body, { title: 'Renamed' })
      // The description alone needs no read: the title isn't touched.
      const described = gitlab([['PUT', `${PROJECT}/merge_requests/12`, { json: request({ description: 'Only this' }) }]])
      yield* described.host.editChange(repository, change, { body: 'Only this' })
      assert.deepStrictEqual(
        described.sent.map((one) => [one.method, one.body]),
        [['PUT', { description: 'Only this' }]],
      )
      // A stacked change goes into another branch once the one below merges.
      const based = gitlab([['PUT', `${PROJECT}/merge_requests/12`, { json: request() }]])
      yield* based.host.editChange(repository, change, { base: 'main' })
      assert.deepStrictEqual(
        based.sent.map((one) => [one.method, one.body]),
        [['PUT', { target_branch: 'main' }]],
      )
      // An account that may not edit it is refused, as forbidden, while its token works.
      const refusing = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12`, { status: 401, json: { message: '401 Unauthorized' } }],
        ['GET', `${API}/user`, { json: user(5, 'you') }],
      ])
      assert.deepInclude(yield* Effect.flip(refusing.host.editChange(repository, change, { body: 'No' })), {
        reason: 'forbidden',
        status: 401,
      })
    }),
  )

  it.effect('merges only the head it saw, squashed where the project prefers it', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([['PUT', `${PROJECT}/merge_requests/12/merge`, { json: request({ state: 'merged', draft: false }) }]])
      assert.strictEqual((yield* host.merge(repository, change)).state, 'merged')
      assert.deepStrictEqual(sent[0]?.body, { squash: true, sha: 'a4f0330b' })
      yield* host.merge({ ...repository, merges: ['merge'] }, { ...change, headSha: null })
      assert.deepStrictEqual(sent[1]?.body, { squash: false })
    }),
  )

  it.effect('turns auto-merge on, in the way asked, and says when it is on', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12/merge`, { json: request({ draft: false, merge_when_pipeline_succeeds: true }) }],
      ])
      assert.deepInclude(yield* host.merge(repository, change, { auto: true, method: 'merge' }), { state: 'open', autoMerge: true })
      // Both words, for servers older and newer than auto_merge.
      assert.deepStrictEqual(sent[0]?.body, { squash: false, sha: 'a4f0330b', auto_merge: true, merge_when_pipeline_succeeds: true })
    }),
  )

  it.effect('says how a branch merges: its merge trains where the project has them, auto-merge, and the server', () =>
    Effect.gen(function* () {
      const project = { id: 34675721, path_with_namespace: 'meridian/payments/api', web_url: repository.webUrl }
      const trains = gitlab([
        ['GET', PROJECT, { json: { ...project, merge_trains_enabled: true } }],
        ['GET', `${API}/version`, { json: { version: '17.11.2-ee', revision: 'abc' } }],
      ])
      assert.deepStrictEqual(yield* trains.host.mergeWays(repository, 'main'), {
        queue: 'merge_train',
        autoMerge: true,
        server: 'GitLab 17.11.2-ee',
      })
      // A tier without trains says nothing of them; a server that won't say its version is still read.
      const plain = gitlab([
        ['GET', PROJECT, { json: project }],
        ['GET', `${API}/version`, { status: 403, json: { message: '403 Forbidden' } }],
      ])
      assert.deepStrictEqual(yield* plain.host.mergeWays(repository, 'main'), { queue: null, autoMerge: true, server: null })
    }),
  )

  it.effect('puts a merge request on its merge train at its head, and takes it off again', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['POST', `${PROJECT}/merge_trains/merge_requests/12`, { status: 201, json: [{ id: 1 }] }],
        ['GET', `${PROJECT}/merge_requests/12`, { json: request({ draft: false, merge_when_pipeline_succeeds: true }) }],
        ['POST', `${PROJECT}/merge_requests/12/cancel_merge_when_pipeline_succeeds`, { json: request({ draft: false }) }],
      ])
      assert.deepInclude(yield* host.enqueue(repository, change), { state: 'open', queued: true, autoMerge: true })
      assert.deepStrictEqual(sent[0]?.body, { sha: 'a4f0330b', squash: true, auto_merge: true, when_pipeline_succeeds: true })
      assert.notStrictEqual((yield* host.leaveQueue(repository, change)).autoMerge, true)
      assert.strictEqual(sent.at(-1)?.url, `${PROJECT}/merge_requests/12/cancel_merge_when_pipeline_succeeds`)
      // One on no train, nor set to merge, is left as it is.
      const idle = gitlab([['GET', `${PROJECT}/merge_requests/12`, { json: request({ draft: false }) }]])
      yield* idle.host.leaveQueue(repository, change)
      assert.lengthOf(idle.sent, 1)
    }),
  )

  it.effect('says where a merge request stands on its merge train: in it, taken out for failing checks, merged, or never on one', () =>
    Effect.gen(function* () {
      const MR = `${PROJECT}/merge_requests/12`
      const TRAIN = `${PROJECT}/merge_trains/merge_requests/12`
      // Without queue asked, the train isn't consulted.
      const plain = gitlab([['GET', MR, { json: request({ draft: false }) }]])
      assert.notProperty(yield* plain.host.change(repository, 12), 'queued')
      assert.lengthOf(plain.sent, 2)
      // On a train, the pipeline's commit is the build to read.
      const inTrain = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', TRAIN, { json: { status: 'fresh', pipeline: { sha: 'train-sha', status: 'running' } } }],
      ])
      assert.deepInclude(yield* inTrain.host.change(repository, 12, { queue: true }), {
        queued: true,
        leftQueue: null,
        queueSha: 'train-sha',
      })
      // Both a normal merge and an immediate merge that skipped the train must wait for REST to report it landed.
      const merged = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', TRAIN, { json: { status: 'merged', pipeline: { sha: 'train-sha', status: 'success' } } }],
      ])
      assert.deepInclude(yield* merged.host.change(repository, 12, { queue: true }), { queued: false, leftQueue: 'merged' })
      const skipped = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', TRAIN, { json: { status: 'skip_merged', pipeline: { sha: 'train-sha', status: 'success' } } }],
      ])
      assert.deepInclude(yield* skipped.host.change(repository, 12, { queue: true }), { queued: false, leftQueue: 'merged' })
      // A 404 may mean a failed train was deleted: use its historical train pipeline.
      const historical = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', TRAIN, { status: 404, json: { message: '404 Not found' } }],
        [
          'GET',
          `${MR}/pipelines?per_page=100`,
          {
            json: [
              { id: 9, sha: 'ordinary', ref: 'feature', status: 'failed' },
              { id: 8, sha: 'train-sha', ref: 'refs/merge-requests/12/train', status: 'failed' },
            ],
          },
        ],
      ])
      assert.deepInclude(yield* historical.host.change(repository, 12, { queue: true }), {
        queued: false,
        leftQueue: 'checks',
        queueSha: 'train-sha',
      })
      const merging = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', TRAIN, { json: { status: 'merging', pipeline: { sha: 'train-sha', status: 'success' } } }],
      ])
      assert.isTrue((yield* merging.host.change(repository, 12, { queue: true })).queued)
      for (const answer of [{ status: 404, json: { message: '404 Not found' } }]) {
        const none = gitlab([
          ['GET', MR, { json: request({ draft: false }) }],
          ['GET', TRAIN, answer],
          ['GET', `${MR}/pipelines?per_page=100`, { json: [] }],
        ])
        assert.deepInclude(yield* none.host.change(repository, 12, { queue: true }), { queued: false, leftQueue: null, queueSha: null })
      }
      const forbidden = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', TRAIN, { status: 403, json: { message: '403 Forbidden' } }],
      ])
      const unknown = yield* forbidden.host.change(repository, 12, { queue: true })
      assert.notProperty(unknown, 'queued')
      assert.include(unknown.queueError, '403 Forbidden')
    }),
  )

  it.effect('reads a branch’s head, and whether a merge request has a commit, where the two meet', () =>
    Effect.gen(function* () {
      const base = (id: string) => ({ json: { id, short_id: id.slice(0, 8) } })
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/repository/branches/release%2F1.0`, { json: { name: 'release/1.0', commit: { id: 'tip' }, protected: true } }],
        ['GET', `${PROJECT}/repository/branches/retry`, { json: { name: 'retry', commit: { id: 'tip' }, protected: false } }],
        ['GET', /merge_base\?refs\[\]=a4f0330b&refs\[\]=tip$/, base('tip')],
        ['GET', /merge_base\?refs\[\]=a4f0330b&refs\[\]=newer$/, base('older')],
      ])
      assert.strictEqual(yield* host.branchHead(repository, 'release/1.0'), 'tip')
      assert.isTrue(yield* host.contains(repository, change, 'tip'))
      assert.isFalse(yield* host.contains(repository, change, 'newer'))
      assert.isTrue(yield* host.isProtected!(repository, 'release/1.0'))
      assert.isFalse(yield* host.isProtected!(repository, 'retry'))
      assert.lengthOf(sent, 5)
    }),
  )

  it.effect('says who made a commit as git names them: a bot by the address GitLab gives its access tokens and service accounts', () =>
    Effect.gen(function* () {
      const commit = (name: string, email: string) => ({ json: { id: 'abc', author_name: name, author_email: email } })
      const { host } = gitlab([
        ['GET', `${PROJECT}/repository/commits/token`, commit('Claude', 'project_34675721_bot_3f9a0c@noreply.gitlab.com')],
        ['GET', `${PROJECT}/repository/commits/older`, commit('Fixer', 'project34675721_bot2@noreply.gitlab.example.com')],
        ['GET', `${PROJECT}/repository/commits/service`, commit('CI', 'service_account_group_7_8c1d@noreply.gitlab.com')],
        ['GET', `${PROJECT}/repository/commits/mine`, commit('You Person', 'you@x')],
      ])
      assert.deepStrictEqual(yield* host.madeBy(repository, 'token'), {
        id: 'project_34675721_bot_3f9a0c@noreply.gitlab.com',
        login: 'Claude',
        name: 'Claude',
        bot: true,
      })
      assert.isTrue((yield* host.madeBy(repository, 'older'))?.bot)
      assert.isTrue((yield* host.madeBy(repository, 'service'))?.bot)
      assert.isFalse((yield* host.madeBy(repository, 'mine'))?.bot)
    }),
  )

  it.effect('says why it can’t merge, in GitLab’s words', () =>
    Effect.gen(function* () {
      const statuses = ['ci_must_pass', 'need_rebase', 'something_new']
      const { host } = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12/merge`, { status: 405, json: { message: '405 Method Not Allowed' } }],
        ['GET', `${PROJECT}/merge_requests/12`, () => ({ json: request({ detailed_merge_status: statuses.shift() }) })],
      ])
      const pipeline = yield* Effect.flip(host.merge(repository, change))
      assert.deepStrictEqual([pipeline.reason, pipeline.message], ['rejected', 'A CI/CD pipeline must succeed before merge.'])
      // Nothing to press in Althar: it says where to do it.
      assert.strictEqual(
        (yield* Effect.flip(host.merge(repository, change))).message,
        'The merge request must be rebased. Rebase it on GitLab, then accept it again.',
      )
      assert.strictEqual((yield* Effect.flip(host.merge(repository, change))).message, '405 Method Not Allowed')
    }),
  )

  it.effect('tells a head that moved, and an account that may not merge, from a token that stopped working', () =>
    Effect.gen(function* () {
      const moved = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12/merge`, { status: 409, json: { message: 'SHA does not match HEAD of source branch' } }],
      ])
      assert.strictEqual((yield* Effect.flip(moved.host.merge(repository, change))).status, 409)
      const refused = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12/merge`, { status: 401, json: { message: '401 Unauthorized' } }],
        ['GET', `${API}/user`, { json: user(5, 'you') }],
      ])
      assert.strictEqual((yield* Effect.flip(refused.host.merge(repository, change))).reason, 'forbidden')
      const revoked = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12/merge`, { status: 401, json: { message: '401 Unauthorized' } }],
        ['GET', `${API}/user`, { status: 401, json: { message: '401 Unauthorized' } }],
      ])
      assert.strictEqual((yield* Effect.flip(revoked.host.merge(repository, change))).reason, 'unauthorized')
    }),
  )

  it('reads a job’s state', () => {
    assert.deepStrictEqual(
      ['success', 'running', 'canceled', 'canceling', 'skipped', 'manual', 'pending', 'created', 'scheduled'].map((status) =>
        jobState(status, false),
      ),
      ['passed', 'running', 'cancelled', 'cancelled', 'skipped', 'skipped', 'queued', 'queued', 'queued'],
    )
    assert.strictEqual(jobState('failed', false), 'failed')
    assert.strictEqual(jobState('failed', true), 'neutral')
  })

  it.effect('reads the checks on a head from its newest pipeline’s jobs', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        ['GET', `${PROJECT}/repository/commits/abc/statuses?per_page=100&page=1`, { json: [] }],
        [
          'GET',
          `${PROJECT}/pipelines?sha=abc&per_page=20`,
          {
            json: [
              { id: 3, sha: 'abc', ref: 'main', status: 'success', source: 'external' },
              { id: 2, sha: 'abc', ref: 'althar/mer-231', status: 'failed', source: 'push' },
            ],
          },
        ],
        [
          'GET',
          `${PROJECT}/pipelines/2/jobs?per_page=100`,
          {
            json: [
              job(17007488983, 'unit', 'failed', { failure_reason: 'script_failure' }),
              job(17007488982, 'lint', 'failed', { allow_failure: true }),
              job(17007488981, 'deploy', 'manual', { web_url: null }),
            ],
          },
        ],
        [
          'GET',
          `${PROJECT}/pipelines/2/bridges?per_page=100`,
          {
            json: [
              {
                id: 17007488990,
                name: 'rspec:trigger',
                stage: 'test',
                status: 'success',
                allow_failure: false,
                web_url: 'https://gitlab.com/meridian/payments/api/-/jobs/17007488990',
                downstream_pipeline: { id: 6, status: 'failed', web_url: 'https://gitlab.com/meridian/payments/api/-/pipelines/6' },
              },
              // Trimmed from gitlab-org/gitlab's: not started yet, so no downstream pipeline.
              {
                id: 17014290523,
                name: 'rspec-ee:predictive:trigger',
                status: 'created',
                allow_failure: true,
                web_url: 'https://gitlab.com/meridian/payments/api/-/jobs/17014290523',
                downstream_pipeline: null,
              },
            ],
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.checks(repository, 'abc'), [
        {
          id: 'job:34675721:17007488983',
          name: 'unit',
          state: 'failed',
          url: 'https://gitlab.com/meridian/payments/api/-/jobs/17007488983',
          summary: 'script_failure',
        },
        {
          id: 'job:34675721:17007488982',
          name: 'lint',
          state: 'neutral',
          url: 'https://gitlab.com/meridian/payments/api/-/jobs/17007488982',
          summary: null,
        },
        { id: 'job:34675721:17007488981', name: 'deploy', state: 'skipped', url: null, summary: null },
        // A child pipeline's failure is the trigger job's, whatever the trigger job says of itself.
        {
          id: 'bridge:34675721:17007488990',
          name: 'rspec:trigger',
          state: 'failed',
          url: 'https://gitlab.com/meridian/payments/api/-/pipelines/6',
          summary: null,
        },
        {
          id: 'bridge:34675721:17014290523',
          name: 'rspec-ee:predictive:trigger',
          state: 'queued',
          url: 'https://gitlab.com/meridian/payments/api/-/jobs/17014290523',
          summary: null,
        },
      ])
    }),
  )

  it.effect('folds in statuses an outside CI posted, less the pipeline jobs GitLab lists among them', () =>
    Effect.gen(function* () {
      const unit = job(17007488983, 'unit', 'success')
      const { host } = gitlab([
        [
          'GET',
          `${PROJECT}/repository/commits/abc/statuses?per_page=100&page=1`,
          {
            json: [
              // GitLab's own job, which the pipeline's jobs say too, at the same page.
              { id: 20, name: 'unit', status: 'success', target_url: unit.web_url },
              // An outside CI's, posted twice: the newer one is what its check is.
              { id: 22, name: 'ci/jenkins', status: 'failed', target_url: 'https://ci.example/jobs/7', description: '2 failed' },
              { id: 21, name: 'ci/jenkins', status: 'running', target_url: 'https://ci.example/jobs/7' },
            ],
          },
        ],
        [
          'GET',
          `${PROJECT}/pipelines?sha=abc&per_page=20`,
          { json: [{ id: 2, sha: 'abc', ref: 'main', status: 'success', source: 'push' }] },
        ],
        ['GET', `${PROJECT}/pipelines/2/jobs?per_page=100`, { json: [unit] }],
        ['GET', `${PROJECT}/pipelines/2/bridges?per_page=100`, { json: [] }],
      ])
      assert.deepStrictEqual(yield* host.checks(repository, 'abc'), [
        { id: 'job:34675721:17007488983', name: 'unit', state: 'passed', url: unit.web_url, summary: null },
        { id: 'status:22', name: 'ci/jenkins', state: 'failed', url: 'https://ci.example/jobs/7', summary: '2 failed' },
      ])
    }),
  )

  it.effect('reads an outside CI’s statuses on a commit that has no pipeline', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        [
          'GET',
          `${PROJECT}/repository/commits/abc/statuses?per_page=100&page=1`,
          { json: [{ id: 9, name: 'ci/buildkite', status: 'running', target_url: 'https://buildkite.example/9' }] },
        ],
        ['GET', `${PROJECT}/pipelines?sha=abc&per_page=20`, { json: [] }],
        ['GET', `${PROJECT}/repository/commits/abc/merge_requests`, { json: [] }],
      ])
      assert.deepStrictEqual(yield* host.checks(repository, 'abc'), [
        { id: 'status:9', name: 'ci/buildkite', state: 'running', url: 'https://buildkite.example/9', summary: null },
      ])
      // A commit the project doesn't hold, as a fork's is, has no statuses there: its checks are its pipeline's, if any.
      const elsewhere = gitlab([
        [
          'GET',
          `${PROJECT}/repository/commits/def/statuses?per_page=100&page=1`,
          { status: 404, json: { message: '404 Commit Not Found' } },
        ],
        ['GET', `${PROJECT}/pipelines?sha=def&per_page=20`, { json: [] }],
        ['GET', `${PROJECT}/repository/commits/def/merge_requests`, { json: [] }],
      ])
      assert.deepStrictEqual(yield* elsewhere.host.checks(repository, 'def'), [])
    }),
  )

  it.effect('finds a merged results pipeline through the head’s merge request', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        ['GET', `${PROJECT}/repository/commits/abc/statuses?per_page=100&page=1`, { json: [] }],
        ['GET', /\/pipelines\?sha=/, { json: [] }],
        [
          'GET',
          `${PROJECT}/repository/commits/abc/merge_requests`,
          { json: [request({ iid: 11, state: 'merged', sha: 'abc' }), request({ sha: 'abc' })] },
        ],
        [
          'GET',
          `${PROJECT}/merge_requests/12`,
          { json: request({ sha: 'abc', head_pipeline: { id: 7, project_id: 45049979, sha: 'merge-commit' } }) },
        ],
        ['GET', `${API}/projects/45049979/pipelines/7/jobs?per_page=100`, { json: [job(1, 'unit', 'running')] }],
        ['GET', `${API}/projects/45049979/pipelines/7/bridges?per_page=100`, { json: [] }],
        ['GET', `${PROJECT}/repository/commits/def/merge_requests`, { json: [request({ sha: 'other' })] }],
        ['GET', `${PROJECT}/repository/commits/def/statuses?per_page=100&page=1`, { json: [] }],
      ])
      assert.deepStrictEqual(
        (yield* host.checks(repository, 'abc')).map((check) => [check.id, check.state]),
        [['job:45049979:1', 'running']],
      )
      assert.deepStrictEqual(yield* host.checks(repository, 'def'), [])
    }),
  )

  it.effect('reads the end of a failed job’s log, and says why where it can’t', () =>
    Effect.gen(function* () {
      const log = Array.from({ length: 400 }, (_, index) => `line ${index}`).join('\n')
      const { host } = gitlab([
        ['GET', `${PROJECT}/jobs/1/trace`, { text: log }],
        ['GET', `${PROJECT}/jobs/2/trace`, { status: 403, json: { message: '403 Forbidden' } }],
      ])
      const check = { id: 'job:34675721:1', name: 'unit', state: 'failed' as const, url: null, summary: null }
      const read = yield* host.checkLog(repository, check)
      assert.isTrue(read?.endsWith('line 399'))
      assert.strictEqual(read?.split('\n').length, 150)
      assert.strictEqual((yield* Effect.flip(host.checkLog(repository, { ...check, id: 'job:34675721:2' }))).reason, 'forbidden')
      assert.isNull(yield* host.checkLog(repository, { ...check, id: 'status:3' }))
    }),
  )

  it.effect('hears what was said since a cursor: comments, threads on lines, and verdicts', () =>
    Effect.gen(function* () {
      const you = user(5, 'you')
      const reviewer = user(6, 'reviewer')
      const stranger = user(7, 'stranger')
      const duo = user(8, 'duo', { bot: true })
      const discussions = [
        {
          id: 'd-old',
          individual_note: true,
          notes: [note(100, stranger, 'Old news', '2026-10-01T08:00:00.000Z')],
        },
        {
          id: 'd-said',
          individual_note: true,
          notes: [note(101, stranger, 'Why not a token bucket?', '2026-10-01T09:00:00.000Z')],
        },
        {
          id: '6a9c1750b37d513a43987b574953fceb50b03ce7',
          individual_note: false,
          notes: [
            note(102, reviewer, 'This skips the limiter', '2026-10-01T09:05:00.000Z', {
              type: 'DiffNote',
              resolvable: true,
              resolved: false,
              position: {
                base_sha: 'b',
                head_sha: 'h',
                old_path: 'src/refunds.ts',
                new_path: 'src/refunds.ts',
                old_line: null,
                new_line: 27,
              },
            }),
            note(103, you, 'Fixed', '2026-10-01T09:06:00.000Z', {
              type: 'DiffNote',
              position: { old_path: 'gone.ts', new_path: null, old_line: 4 },
            }),
          ],
        },
        {
          id: 'd-approved',
          individual_note: true,
          notes: [note(104, reviewer, 'approved this merge request', '2026-10-01T09:10:00.000Z', { system: true })],
        },
        {
          id: 'd-changes',
          individual_note: true,
          notes: [note(105, stranger, 'requested changes', '2026-10-01T09:11:00.000Z', { system: true })],
        },
        {
          id: 'd-pushed',
          individual_note: true,
          notes: [note(106, you, 'added 1 commit', '2026-10-01T09:12:00.000Z', { system: true })],
        },
        { id: 'd-bot', individual_note: true, notes: [note(107, duo, 'A summary', '2026-10-01T09:13:00.000Z')] },
      ]
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12/discussions?per_page=100&page=1`, { json: discussions }],
        ['GET', `${PROJECT}/members/all/6`, { json: { id: 6, username: 'reviewer', access_level: 40 } }],
        ['GET', `${PROJECT}/members/all/5`, { json: { id: 5, username: 'you', access_level: 30 } }],
        ['GET', `${PROJECT}/members/all/8`, { json: { id: 8, username: 'duo', access_level: 10 } }],
      ])
      const activity = yield* host.activity(repository, 12, '2026-10-01T09:00:00.000Z')
      assert.deepStrictEqual(
        activity.comments.map((comment) => [
          comment.id,
          comment.author.login,
          comment.member,
          comment.threadId,
          comment.path,
          comment.line,
        ]),
        [
          ['101', 'stranger', false, null, null, null],
          ['102', 'reviewer', true, '6a9c1750b37d513a43987b574953fceb50b03ce7', 'src/refunds.ts', 27],
          ['103', 'you', true, '6a9c1750b37d513a43987b574953fceb50b03ce7', 'gone.ts', 4],
          ['107', 'duo', false, null, null, null],
        ],
      )
      assert.isTrue(activity.comments[3]?.author.bot)
      assert.strictEqual(activity.comments[0]?.url, 'https://gitlab.com/meridian/payments/api/-/merge_requests/12#note_101')
      assert.deepStrictEqual(
        activity.reviews.map((review) => [review.id, review.author.login, review.member, review.verdict, review.at]),
        [
          ['104', 'reviewer', true, 'approved', '2026-10-01T09:10:00.000Z'],
          ['105', 'stranger', false, 'changes_requested', '2026-10-01T09:11:00.000Z'],
        ],
      )
      assert.strictEqual(activity.cursor, '2026-10-01T09:13:00.000Z')
      // Each author asked about once, and a stranger is no one GitLab knows of.
      assert.strictEqual(sent.filter((request) => request.url.includes('/members/all/')).length, 4)
      const quiet = yield* host.activity(repository, 12, '2026-10-02T00:00:00.000Z')
      assert.deepStrictEqual([quiet.comments, quiet.reviews, quiet.cursor], [[], [], '2026-10-02T00:00:00.000Z'])
    }),
  )

  it('reads a verdict from how its system note starts, and only from a system note', () => {
    const said = (body: string, system = true) => note(1, user(6, 'reviewer'), body, '2026-10-01T09:00:00.000Z', { system })
    assert.deepStrictEqual(
      [
        'approved this merge request',
        'Approved this merge request',
        'approved',
        'requested changes',
        'Requested changes on this merge request',
        'unapproved this merge request',
        'requested review from @reviewer',
        'added 1 commit',
      ].map((body) => verdictOf(said(body))),
      ['approved', 'approved', 'approved', 'changes_requested', 'changes_requested', undefined, undefined, undefined],
    )
    assert.isUndefined(verdictOf(said('approved this merge request', false)))
  })

  it.effect('reads every page of a busy merge request’s threads', () =>
    Effect.gen(function* () {
      const said = (id: number) => ({
        id: `d${id}`,
        individual_note: true,
        notes: [note(id, user(5, 'you'), `Comment ${id}`, `2026-10-01T09:${String(id % 60).padStart(2, '0')}:00.000Z`)],
      })
      const { host } = gitlab([
        ['GET', /discussions\?per_page=100&page=1$/, { json: Array.from({ length: 100 }, (_, index) => said(index)) }],
        ['GET', /discussions\?per_page=100&page=2$/, { json: [said(100)] }],
        ['GET', `${PROJECT}/members/all/5`, { json: { access_level: 50 } }],
      ])
      const activity = yield* host.activity(repository, 12, null)
      assert.strictEqual(activity.comments.length, 101)
      assert.isTrue(activity.comments.some((comment) => comment.body === 'Comment 100'))
    }),
  )

  it.effect('replies in a thread, or in the conversation', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'POST',
          `${PROJECT}/merge_requests/12/notes`,
          { status: 201, json: note(201, user(5, 'you'), 'Done', '2026-10-01T10:00:00.000Z') },
        ],
        [
          'POST',
          `${PROJECT}/merge_requests/12/discussions/6a9c/notes`,
          { status: 201, json: note(202, user(5, 'you'), 'Fixed in abc', '2026-10-01T10:01:00.000Z', { type: 'DiffNote' }) },
        ],
      ])
      const conversation = yield* host.reply(repository, 12, { body: 'Done', threadId: null })
      assert.deepStrictEqual([conversation.id, conversation.threadId, conversation.body], ['201', null, 'Done'])
      const thread = yield* host.reply(repository, 12, { body: 'Fixed in abc', threadId: '6a9c' })
      assert.deepStrictEqual([thread.id, thread.threadId], ['202', '6a9c'])
      assert.deepStrictEqual(sent[1]?.body, { body: 'Fixed in abc' })
    }),
  )

  it.effect('pushes as oauth2, with the token as its password', () =>
    Effect.gen(function* () {
      const { host } = gitlab([])
      assert.deepStrictEqual(yield* host.pushTarget(repository), {
        url: 'https://gitlab.com/meridian/payments/api.git',
        header: `Authorization: Basic ${Buffer.from('oauth2:glpat-t').toString('base64')}`,
      })
    }),
  )
})

// Trimmed from gitlab.com's answer for gitlab-org/cli#8592, renamed.
const issue = (overrides: Record<string, unknown> = {}) => ({
  id: 205729782,
  iid: 231,
  project_id: 34675721,
  title: 'Rate-limit refunds like charges',
  description: 'Refunds skip the limiter.',
  state: 'opened',
  labels: ['payments', 'type::bug'],
  assignees: [user(5, 'you')],
  created_at: '2026-10-02T09:14:07.112Z',
  updated_at: '2026-10-07T16:25:33.584Z',
  web_url: 'https://gitlab.com/meridian/payments/api/-/work_items/231',
  references: { short: '#231', relative: '#231', full: 'meridian/payments/api#231' },
  issue_type: 'issue',
  type: 'ISSUE',
  severity: 'UNKNOWN',
  status: null,
  ...overrides,
})

const AT = `${API}/projects/meridian%2Fpayments%2Fapi`
const open: Issue = {
  id: '205729782',
  ref: 'meridian/payments/api#231',
  key: '#231',
  title: 'Rate-limit refunds like charges',
  body: '',
  url: 'https://gitlab.com/meridian/payments/api/-/work_items/231',
  status: { name: 'Open', category: 'todo' },
  priority: null,
  assignees: [],
  labels: ['payments'],
  container: 'meridian/payments/api',
  updatedAt: '2026-10-07T16:25:33.584Z',
}

describe('GitLab as a tracker', () => {
  it.effect('reads an issue by its project and number', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', `${API}/projects/meridian%2Fpayments%2Fapi/issues/231`, { json: issue() }],
        [
          'GET',
          `${API}/projects/meridian%2Fpayments%2Fapi/issues/232`,
          { json: issue({ iid: 232, state: 'closed', description: null, assignees: null, labels: undefined }) },
        ],
      ])
      assert.deepStrictEqual(yield* host.issue('meridian/payments/api#231'), {
        id: '205729782',
        ref: 'meridian/payments/api#231',
        key: '#231',
        title: 'Rate-limit refunds like charges',
        body: 'Refunds skip the limiter.',
        url: 'https://gitlab.com/meridian/payments/api/-/work_items/231',
        status: { name: 'Open', category: 'todo' },
        priority: null,
        assignees: [{ id: '5', login: 'you', name: 'You Person', bot: false }],
        labels: ['payments', 'type::bug'],
        container: 'meridian/payments/api',
        updatedAt: '2026-10-07T16:25:33.584Z',
        createdAt: '2026-10-02T09:14:07.112Z',
        milestone: null,
        type: 'Issue',
        due: null,
        estimate: null,
      })
      assert.strictEqual(sent[0]?.headers.authorization, 'Bearer glpat-t')
      const closed = yield* host.issue('meridian/payments/api#232')
      assert.deepStrictEqual(
        [closed.status, closed.body, closed.assignees, closed.labels],
        [{ name: 'Closed', category: 'done' }, '', [], []],
      )
      assert.strictEqual((yield* Effect.flip(host.issue('MER-231'))).reason, 'not_found')
      assert.strictEqual((yield* Effect.flip(host.issue('#231'))).reason, 'not_found')
    }),
  )

  it.effect('reads its milestone, kind, due day and weight, by plain names', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        [
          'GET',
          `${API}/projects/meridian%2Fpayments%2Fapi/issues/231`,
          {
            json: issue({
              milestone: { id: 41, iid: 3, project_id: 34675721, title: 'Q4 launch', state: 'active' },
              issue_type: 'incident',
              due_date: '2025-11-30',
              weight: 3,
            }),
          },
        ],
        ['GET', `${API}/projects/meridian%2Fpayments%2Fapi/issues/232`, { json: issue({ iid: 232, issue_type: 'key_result' }) }],
      ])
      const found = yield* host.issue('meridian/payments/api#231')
      assert.deepStrictEqual(
        [found.milestone, found.type, found.due, found.estimate],
        [{ id: '41', name: 'Q4 launch' }, 'Incident', '2025-11-30', 3],
      )
      // GitLab has no parent, cycle or components to say: they are left out, not null.
      assert.deepStrictEqual([found.parent, found.cycle, found.components, found.project], [undefined, undefined, undefined, undefined])
      // A kind GitLab adds later goes by its own name.
      assert.strictEqual((yield* host.issue('meridian/payments/api#232')).type, 'key_result')
    }),
  )

  it.effect('finds issues as a query narrows them, in a project or everywhere, newest change first', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'GET',
          /\/issues\?/,
          { json: [issue(), issue({ iid: 9, references: undefined, web_url: 'https://gitlab.com/meridian/web/-/issues/9' })] },
        ],
      ])
      const asked = (at: number) => {
        const url = new URL(sent[at]?.url ?? '')
        return [url.pathname, Object.fromEntries(url.searchParams)]
      }
      const found = yield* host.find({ text: ' rate limit ', container: 'meridian/payments/api', state: 'closed', limit: 7 })
      assert.deepStrictEqual(asked(0), [
        '/api/v4/projects/meridian%2Fpayments%2Fapi/issues',
        { scope: 'all', state: 'closed', search: 'rate limit', order_by: 'updated_at', sort: 'desc', per_page: '7' },
      ])
      // In a project, each is said to be there.
      assert.deepStrictEqual(
        found.issues.map((one) => one.container),
        ['meridian/payments/api', 'meridian/payments/api'],
      )
      // A page short of what was asked is the last.
      assert.isNull(found.next)
      const mine = yield* host.find({ state: 'open', mine: true, limit: 500 })
      assert.deepStrictEqual(asked(1), [
        '/api/v4/issues',
        { scope: 'assigned_to_me', state: 'opened', order_by: 'updated_at', sort: 'desc', per_page: '100' },
      ])
      assert.deepStrictEqual(
        mine.issues.map((one) => one.ref),
        ['meridian/payments/api#231', 'meridian/web#9'],
      )
      // Everywhere and anyone's: those the account made.
      yield* host.find({ state: 'all', limit: 20 })
      assert.deepStrictEqual(asked(2), [
        '/api/v4/issues',
        { scope: 'created_by_me', state: 'all', order_by: 'updated_at', sort: 'desc', per_page: '20' },
      ])
      assert.strictEqual((yield* Effect.flip(host.find({ container: 'meridian', state: 'open', limit: 5 }))).reason, 'not_found')
      assert.lengthOf(sent, 3)
    }),
  )

  describe('narrowing a search', () => {
    const query = (narrowed: Partial<IssueQuery> = {}): IssueQuery => ({
      container: 'meridian/payments/api',
      state: 'all',
      limit: 10,
      ...narrowed,
    })
    const status = (names: ReadonlyArray<string>, categories: ReadonlyArray<StatusCategory> = []) => ({ names, categories })
    /** What the list is asked beyond its bound, its order and its page. */
    const narrowed = (asked: Partial<IssueQuery>, assignee?: string | null) => {
      const params = issueParamsOf(query(asked), assignee === undefined ? {} : { assignee })
      if (params === null) return null
      for (const kept of ['scope', 'order_by', 'sort', 'per_page']) params.delete(kept)
      return [...params].map(([key, value]) => `${key}=${value}`).join('&')
    }

    it('asks for labels, a milestone, when it last changed and who it is assigned to by GitLab’s parameters', () => {
      assert.strictEqual(
        narrowed({ labels: ['payments', ' type::bug '], milestone: 'Q4 launch', updatedSince: '2026-11-01T08:00:00Z' }),
        'state=all&labels=payments,type::bug&milestone=Q4 launch&updated_after=2026-11-01T08:00:00Z',
      )
      assert.strictEqual(narrowed({ assignee: null }), 'state=all&assignee_id=None')
      // Taken as a username, unless GitLab said whose it is.
      assert.strictEqual(narrowed({ assignee: '@sam' }), 'state=all&assignee_username=sam')
      assert.strictEqual(narrowed({ assignee: 'Sam Rivera' }, 'sam'), 'state=all&assignee_username=sam')
      assert.isNull(narrowed({ assignee: 'nobody' }, null))
      assert.strictEqual(narrowed({ text: ' rate limit ' }), 'state=all&search=rate limit')
    })

    it('finds GitLab’s two statuses by their names or categories, with the state it is asked in', () => {
      assert.deepStrictEqual(issueStatesOf({ state: 'all', status: status(['OPENED', 'done']) }), ['opened', 'closed'])
      assert.deepStrictEqual(issueStatesOf({ state: 'all', status: status([], ['cancelled', 'started']) }), [])
      assert.strictEqual(narrowed({ status: status(['Open']) }), 'state=opened')
      assert.strictEqual(narrowed({ status: status([], ['done']) }), 'state=closed')
      assert.strictEqual(narrowed({ status: status(['open', 'closed']) }), 'state=all')
      assert.strictEqual(narrowed({ state: 'open', status: status(['open', 'closed']) }), 'state=opened')
      assert.isNull(narrowed({ state: 'open', status: status(['Closed']) }))
      assert.isNull(narrowed({ status: status(['In Review']) }))
    })

    it('finds the project’s own issues by number in its list, and pages it from its cursor', () => {
      assert.strictEqual(narrowed({ keys: ['#12', 'Meridian/Payments/API#13'] }), 'state=all&iids[]=12&iids[]=13')
      // Another project's is read on its own.
      assert.isNull(narrowed({ keys: ['#12', 'meridian/web#3'] }))
      assert.isNull(issueParamsOf({ state: 'all', limit: 5, keys: ['meridian/web#3'] }))
      const paged = issueParamsOf(query({ cursor: '3', limit: 500 }))
      assert.deepStrictEqual([paged?.get('per_page'), paged?.get('page')], ['100', '3'])
      assert.isFalse(issueParamsOf(query())?.has('page'))
    })

    it.effect('asks the project who an assignee is, and finds none for no one there, without asking for issues', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([
          [
            'GET',
            `${AT}/members/all?query=Sam%20Rivera&per_page=100&page=1`,
            { json: [user(6, 'sam', { name: 'Sam Rivera' }), user(7, 'samuel')] },
          ],
          ['GET', `${AT}/members/all?query=Alex&per_page=100&page=1`, { json: [user(8, 'alexandra')] }],
          ['GET', /\/issues\?/, { json: [issue()] }],
        ])
        const found = yield* host.find(query({ assignee: 'Sam Rivera' }))
        assert.lengthOf(found.issues, 1)
        assert.strictEqual(new URL(sent.at(-1)?.url ?? '').searchParams.get('assignee_username'), 'sam')
        const asked = sent.length
        assert.deepStrictEqual(yield* host.find(query({ assignee: 'Alex' })), { issues: [], next: null })
        assert.deepStrictEqual(yield* host.find(query({ status: status(['In Review']) })), { issues: [], next: null })
        assert.lengthOf(sent, asked + 1)
        // Everywhere, an assignee is a username, and no one is asked who it is.
        yield* host.find({ state: 'open', assignee: 'sam', limit: 5 })
        assert.strictEqual(new URL(sent.at(-1)?.url ?? '').searchParams.get('assignee_username'), 'sam')
      }),
    )

    it.effect('refuses what it can’t find by, before asking', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([])
        for (const refused of [
          query({ project: 'Roadmap' }),
          query({ cycle: 'current' }),
          query({ priority: ['high'] }),
          query({ parent: '#3' }),
          { state: 'all', limit: 5, keys: ['#3'] } satisfies IssueQuery,
          query({ keys: ['MER-3', 'meridian/web#3'] }),
        ]) {
          const failed = yield* Effect.flip(host.find(refused))
          assert.strictEqual(failed.reason, 'rejected')
        }
        assert.lengthOf(sent, 0)
      }),
    )

    it.effect('reads on while a page comes back full', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([
          [
            'GET',
            /\/issues\?/,
            (request) => ({ json: new URL(request.url).searchParams.get('page') === '2' ? [issue()] : [issue(), issue({ iid: 232 })] }),
          ],
        ])
        const first = yield* host.find(query({ limit: 2 }))
        assert.strictEqual(first.next, '2')
        const second = yield* host.find(query({ limit: 2, cursor: first.next ?? '' }))
        assert.strictEqual(new URL(sent.at(-1)?.url ?? '').searchParams.get('page'), '2')
        assert.isNull(second.next)
      }),
    )

    it.effect('reads issues of other projects by number one by one, leaving out those it hasn’t, narrowed as asked, and pages them', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([
          ['GET', `${AT}/issues/231`, { json: issue() }],
          ['GET', `${AT}/issues/232`, { json: issue({ iid: 232, state: 'closed', updated_at: '2026-10-08T00:00:00Z' }) }],
          ['GET', `${API}/projects/meridian%2Fweb/issues/9`, { json: issue({ iid: 9, labels: [], updated_at: '2026-10-09T00:00:00Z' }) }],
          ['GET', `${API}/projects/meridian%2Fweb/issues/10`, { status: 404, json: { message: '404 Not found' } }],
        ])
        const keys = ['#231', '#232', 'meridian/web#9', 'meridian/web#10']
        const found = yield* host.find(query({ keys, labels: ['PAYMENTS'], limit: 1 }))
        assert.deepStrictEqual(
          found.issues.map((one) => one.ref),
          ['meridian/payments/api#232'],
        )
        assert.strictEqual(found.next, '1')
        assert.lengthOf(sent, 4)
        assert.isFalse(sent.some((request) => request.url.includes('/issues?')))
        const rest = yield* host.find(query({ keys, labels: ['PAYMENTS'], limit: 1, cursor: '1' }))
        assert.deepStrictEqual(
          rest.issues.map((one) => one.ref),
          ['meridian/payments/api#231'],
        )
        assert.isNull(rest.next)
        // Without a project, each is where its ref says.
        const anywhere = yield* host.find({ state: 'open', keys: ['meridian/web#9', 'meridian/payments/api#232'], limit: 5 })
        assert.deepStrictEqual(
          anywhere.issues.map((one) => one.ref),
          ['meridian/web#9'],
        )
      }),
    )
  })

  it.effect('reads an issue’s latest comments, oldest first, leaving out GitLab’s own notes of what changed', () =>
    Effect.gen(function* () {
      const said = (id: number, body: string, at: string, system = false) => ({
        id,
        body,
        author: user(id === 3 ? 6 : 5, id === 3 ? 'sam' : 'you', id === 3 ? { name: 'Sam Rivera' } : {}),
        created_at: at,
        updated_at: at,
        system,
        noteable_type: 'Issue',
      })
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/projects/meridian%2Fpayments%2Fapi/issues/231/notes?sort=desc&order_by=created_at&per_page=100`,
          {
            json: [
              said(4, 'added ~docs label', '2026-10-09T10:00:00Z', true),
              said(3, 'Looks right to me.', '2026-10-08T10:00:00Z'),
              said(2, 'Picked up', '2026-10-07T10:00:00Z'),
              said(1, 'First go', '2026-10-06T10:00:00Z'),
            ],
          },
        ],
      ])
      const comments = yield* host.comments(open, 2)
      assert.deepStrictEqual(comments, [
        { author: { id: '5', login: 'you', name: 'You Person', bot: false }, body: 'Picked up', at: '2026-10-07T10:00:00Z' },
        { author: { id: '6', login: 'sam', name: 'Sam Rivera', bot: false }, body: 'Looks right to me.', at: '2026-10-08T10:00:00Z' },
      ])
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('lists the account’s open issues, everywhere or in one project', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/issues?scope=assigned_to_me&state=opened&order_by=updated_at&sort=desc&per_page=5`,
          {
            json: [issue(), issue({ iid: 9, references: undefined, web_url: 'https://gitlab.com/meridian/web/-/issues/9' })],
          },
        ],
        [
          'GET',
          `${API}/projects/meridian%2Fweb/issues?scope=assigned_to_me&state=opened&order_by=updated_at&sort=desc&per_page=50`,
          { json: [issue({ iid: 9, references: undefined })] },
        ],
      ])
      assert.deepStrictEqual(
        (yield* host.mine({ limit: 5 })).map((found) => [found.ref, found.container]),
        [
          ['meridian/payments/api#231', 'meridian/payments/api'],
          ['meridian/web#9', 'meridian/web'],
        ],
      )
      assert.deepStrictEqual(
        (yield* host.mine({ container: 'meridian/web' })).map((found) => found.ref),
        ['meridian/web#9'],
      )
      assert.strictEqual(sent.length, 2)
    }),
  )

  it.effect('comments on an issue, and leaves linking to the merge request’s mention', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['POST', `${API}/projects/meridian%2Fpayments%2Fapi/issues/231/notes`, { status: 201, json: { id: 1 } }],
      ])
      const found: Issue = {
        id: '205729782',
        ref: 'meridian/payments/api#231',
        key: '#231',
        title: 't',
        body: '',
        url: '',
        status: { name: 'Open', category: 'todo' },
        priority: null,
        assignees: [],
        labels: [],
        container: 'meridian/payments/api',
        updatedAt: '',
      }
      yield* host.comment(found, 'Picked up')
      assert.deepStrictEqual(sent[0]?.body, { body: 'Picked up' })
      yield* host.link(found, { url: 'https://gitlab.com/meridian/payments/api/-/merge_requests/12', title: 'MR !12' })
      // An issue has no In Progress of its own: it is left open, as it is.
      assert.deepStrictEqual(yield* host.start(found), { moved: false, status: { name: 'Open', category: 'todo' } })
      assert.strictEqual(sent.length, 1)
      assert.isFalse(host.capabilities.links)
      assert.isFalse(host.capabilities.starts)
      assert.strictEqual((yield* Effect.flip(host.comment({ ...found, ref: 'MER-1' }, 'x'))).reason, 'not_found')
    }),
  )
  it.effect('lists the projects it can file issues in, last active first, leaving out those without issues', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/projects?membership=true&min_access_level=10&archived=false&with_issues_enabled=true&order_by=last_activity_at&per_page=100&simple=true&page=1`,
          {
            json: [
              {
                id: 34675721,
                name: 'api',
                path_with_namespace: 'meridian/payments/api',
                web_url: 'https://gitlab.com/meridian/payments/api',
              },
              { id: 34675722, path_with_namespace: 'meridian/wiki', issues_enabled: false },
              { id: 34675723, path_with_namespace: 'you/notes', issues_enabled: true },
            ],
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.containers(), [
        { id: 'meridian/payments/api', key: 'meridian/payments/api', name: 'meridian/payments/api' },
        { id: 'you/notes', key: 'you/notes', name: 'you/notes' },
      ])
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('follows the projects page after page until a page comes short', () =>
    Effect.gen(function* () {
      const projects = (page: number, count: number) =>
        Array.from({ length: count }, (_, at) => ({ id: page * 100 + at, path_with_namespace: `meridian/project-${page}-${at}` }))
      const listed = `${API}/projects?membership=true&min_access_level=10&archived=false&with_issues_enabled=true&order_by=last_activity_at&per_page=100&simple=true&page=`
      const { host, sent } = gitlab([
        ['GET', `${listed}1`, { json: projects(1, 100) }],
        ['GET', `${listed}2`, { json: projects(2, 1) }],
      ])
      const found = yield* host.containers()
      assert.lengthOf(found, 101)
      assert.strictEqual(found.at(-1)?.id, 'meridian/project-2-0')
      assert.deepStrictEqual(
        sent.map((request) => request.url),
        [`${listed}1`, `${listed}2`],
      )
    }),
  )

  it.effect('files an issue in a project, its labels as one list, or none', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['POST', `${API}/projects/meridian%2Fpayments%2Fapi/issues`, { status: 201, json: issue({ assignees: [] }) }],
      ])
      const filed = yield* host.create('meridian/payments/api', {
        title: 'Rate-limit refunds like charges',
        body: 'Refunds skip the limiter.',
        labels: ['payments', 'type::bug'],
      })
      assert.deepStrictEqual([filed.ref, filed.labels, filed.assignees], ['meridian/payments/api#231', ['payments', 'type::bug'], []])
      assert.deepStrictEqual(sent[0]?.body, {
        title: 'Rate-limit refunds like charges',
        description: 'Refunds skip the limiter.',
        labels: 'payments,type::bug',
      })
      yield* host.create('meridian/payments/api', { title: 'Rate-limit refunds like charges', body: '', labels: [] })
      assert.deepStrictEqual(sent[1]?.body, { title: 'Rate-limit refunds like charges', description: '' })
    }),
  )

  it.effect('files one with its people, milestone, weight, kind and due day as it files it', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['POST', `${AT}/issues`, { status: 201, json: issue({ issue_type: 'task', due_date: '2025-11-30' }) }],
      ])
      const filed = yield* host.create('meridian/payments/api', {
        title: 'Rate-limit refunds like charges',
        body: 'Refunds skip the limiter.',
        labels: [],
        fields: {
          assignee: {
            add: [
              { id: '6', name: 'Sam Rivera' },
              { id: '5', name: 'You Person' },
            ],
            remove: [],
          },
          milestone: { id: '41', name: 'Q4 launch' },
          estimate: 2,
          type: { id: 'task', name: 'Task' },
          due: '2025-11-30',
        },
      })
      assert.deepStrictEqual(sent[0]?.body, {
        title: 'Rate-limit refunds like charges',
        description: 'Refunds skip the limiter.',
        assignee_ids: [6, 5],
        milestone_id: 41,
        weight: 2,
        issue_type: 'task',
        due_date: '2025-11-30',
      })
      assert.deepStrictEqual([filed.type, filed.due], ['Task', '2025-11-30'])
      // None, or no one, is filed without.
      yield* host.create('meridian/payments/api', {
        title: 't',
        body: '',
        labels: [],
        fields: { assignee: null, milestone: null, estimate: null, due: null },
      })
      assert.deepStrictEqual(sent[1]?.body, { title: 't', description: '' })
      // What GitLab sets once it is filed is refused on the filing: Althar sets it after.
      const later = yield* Effect.flip(host.create('meridian/payments/api', { title: 't', body: '', labels: [], fields: { close: true } }))
      assert.deepStrictEqual([later.reason, later.message.endsWith('Althar sets it once the issue is filed')], ['rejected', true])
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('says what it was given isn’t a project, without asking, and when GitLab doesn’t find one', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['POST', `${API}/projects/meridian%2Fgone/issues`, { status: 404, json: { message: '404 Project Not Found' } }],
      ])
      for (const container of ['meridian', '', 'meridian/api#12', 'meridian//api'])
        assert.deepStrictEqual(
          (yield* Effect.flip(host.create(container, { title: 't', body: '', labels: [] }))).message,
          `Not a GitLab project: ${container}`,
        )
      assert.lengthOf(sent, 0)
      const gone = yield* Effect.flip(host.create('meridian/gone', { title: 't', body: '', labels: [] }))
      assert.deepStrictEqual([gone.reason, gone.message], ['not_found', '404 Project Not Found'])
    }),
  )
})

describe('GitLab listing merge requests', () => {
  it.effect('asks for them newest change first, narrowed as asked, one more than the limit, and reads what holds each up', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', `${API}/user`, { json: user(5, 'you') }],
        [
          'GET',
          /\/merge_requests\?/,
          {
            json: [
              request({ detailed_merge_status: 'requested_changes' }),
              request({ iid: 13, title: 'Send back', draft: false, work_in_progress: false, detailed_merge_status: 'not_approved' }),
              request({ iid: 14, detailed_merge_status: 'ci_still_running' }),
            ],
          },
        ],
      ])
      const list = yield* host.listChanges(repository, {
        state: 'merged',
        author: 'ninemate',
        text: 'rate limit',
        reviewRequested: true,
        draft: true,
        limit: 2,
      })
      const asked = new URL(sent.find((one) => one.url.includes('/merge_requests'))?.url ?? '')
      assert.strictEqual(asked.pathname, '/api/v4/projects/34675721/merge_requests')
      assert.deepStrictEqual(Object.fromEntries(asked.searchParams), {
        state: 'merged',
        order_by: 'updated_at',
        sort: 'desc',
        per_page: '3',
        author_username: 'ninemate',
        search: 'rate limit',
        in: 'title',
        reviewer_username: 'you',
        wip: 'yes',
      })
      assert.isTrue(list.more)
      assert.deepStrictEqual(
        list.changes.map((change) => [change.number, change.title, change.draft, change.body, change.reviewDecision, change.checks]),
        [
          [12, 'Rate-limit refunds', true, '', 'changes_requested', null],
          [13, 'Send back', false, '', 'review_required', null],
        ],
      )
    }),
  )

  it.effect('names the scope it lacks where GitLab refuses', () =>
    Effect.gen(function* () {
      const { host } = gitlab([['GET', /\/merge_requests\?/, { status: 403, json: { error: 'insufficient_scope' } }]])
      const refused = yield* Effect.flip(host.listChanges(repository, { state: 'open', limit: 30 }))
      assert.deepInclude(refused, { reason: 'forbidden', scope: 'read_api' })
    }),
  )

  describe('changing an issue', () => {
    it('changes all it has, files with what it can, and puts several people on one', () => {
      const { capabilities } = gitlab([]).host
      assert.deepStrictEqual(capabilities.changes, [
        'status',
        'close',
        'assignee',
        'labels',
        'milestone',
        'estimate',
        'type',
        'due',
        'title',
        'description',
      ])
      assert.deepStrictEqual(capabilities.creates, ['assignee', 'milestone', 'estimate', 'type', 'due'])
      assert.strictEqual(capabilities.assignees, 'many')
    })

    it.effect('offers open and closed, the project’s labels, its people found by a name, its active milestones and GitLab’s kinds', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([
          [
            'GET',
            `${AT}/labels?per_page=100&page=1`,
            {
              json: [
                { id: 1, name: 'payments' },
                { id: 2, name: 'type::bug' },
              ],
            },
          ],
          ['GET', `${AT}/members/all?query=sam&per_page=100&page=1`, { json: [user(6, 'sam', { name: 'Sam Rivera' })] }],
          ['GET', `${AT}/milestones?state=active&per_page=100&page=1`, { json: [{ id: 41, iid: 3, title: 'Q4 launch' }] }],
        ])
        assert.deepStrictEqual(
          (yield* host.choices(open, 'status')).map((one) => one.id),
          ['reopen', 'close'],
        )
        assert.deepStrictEqual(
          (yield* host.choices(open, 'labels')).map((one) => one.name),
          ['payments', 'type::bug'],
        )
        assert.deepStrictEqual(yield* host.choices(open, 'assignee', 'sam'), [{ id: '6', name: 'Sam Rivera', also: ['sam'] }])
        assert.deepStrictEqual(yield* host.choices(open, 'milestone'), [{ id: '41', name: 'Q4 launch' }])
        assert.deepStrictEqual(yield* host.choices(open, 'type'), [
          { id: 'issue', name: 'Issue' },
          { id: 'incident', name: 'Incident' },
          { id: 'test_case', name: 'Test case' },
          { id: 'task', name: 'Task' },
        ])
        // GitLab's kinds are its own, fixed: nothing is asked for them.
        assert.lengthOf(sent, 3)
      }),
    )

    it.effect('offers the same for an issue still to be filed in a project, by its path, and says a path isn’t one', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([
          [
            'GET',
            `${API}/projects/meridian%2Fweb/milestones?state=active&per_page=100&page=1`,
            { json: [{ id: 52, iid: 1, title: 'Beta' }] },
          ],
          ['GET', `${API}/projects/meridian%2Fweb/members/all?per_page=100&page=1`, { json: [user(5, 'you')] }],
        ])
        assert.deepStrictEqual(yield* host.choicesIn('meridian/web', 'milestone'), [{ id: '52', name: 'Beta' }])
        assert.deepStrictEqual(yield* host.choicesIn('meridian/web', 'assignee'), [{ id: '5', name: 'You Person', also: ['you'] }])
        assert.deepStrictEqual(
          (yield* host.choicesIn('meridian/web', 'type')).map((one) => one.id),
          ['issue', 'incident', 'test_case', 'task'],
        )
        assert.deepStrictEqual(
          (yield* host.choicesIn('meridian/web', 'status')).map((one) => one.name),
          ['Open', 'Closed'],
        )
        assert.strictEqual((yield* Effect.flip(host.choicesIn('meridian', 'milestone'))).reason, 'not_found')
        assert.lengthOf(sent, 2)
      }),
    )

    it.effect('refuses, in words to pass on, what GitLab’s issues haven’t or Althar can’t set yet, before asking anything', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([])
        const refused = (field: string) => `Althar can’t change an issue’s ${field} here: `
        const project = yield* Effect.flip(host.update(open, { project: { id: '1', name: 'meridian/web' } }))
        assert.deepStrictEqual(
          [project.reason, project.message],
          [
            'rejected',
            `${refused('project')}a GitLab issue’s project is where it lives: moving it to another is GitLab’s own Move, on the issue`,
          ],
        )
        assert.strictEqual(
          (yield* Effect.flip(host.update(open, { parent: { id: '1', ref: 'meridian/web#1', key: '#1' } }))).message,
          `${refused('parent')}GitLab’s epics are a group’s, on its paid tiers: Althar can’t set one yet`,
        )
        assert.strictEqual(
          (yield* Effect.flip(host.update(open, { cycle: null }))).message,
          `${refused('cycle')}GitLab’s iterations are a group’s, on its paid tiers: Althar can’t set one yet`,
        )
        assert.strictEqual(
          (yield* Effect.flip(host.update(open, { components: [] }))).message,
          `${refused('components')}GitLab’s issues have no components: a label says what part of the project one is about`,
        )
        assert.match((yield* Effect.flip(host.update(open, { priority: 'urgent' }))).message, /have no priority/)
        // Their choices are refused alike.
        assert.match((yield* Effect.flip(host.choices(open, 'project'))).message, /GitLab’s own Move/)
        assert.strictEqual((yield* Effect.flip(host.choicesIn('meridian/web', 'cycle'))).reason, 'rejected')
        assert.strictEqual((yield* Effect.flip(host.choicesIn('meridian/web', 'components'))).reason, 'rejected')
        // And filing one with them.
        assert.strictEqual(
          (yield* Effect.flip(host.create('meridian/web', { title: 't', body: '', labels: [], fields: { cycle: null } }))).reason,
          'rejected',
        )
        assert.lengthOf(sent, 0)
      }),
    )

    it.effect('changes it in one edit, labels by name, every field it has, and reads it as GitLab answers', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([['PUT', `${AT}/issues/231`, { json: issue({ state: 'closed', title: 'Refunds, rate-limited' }) }]])
        const changed = yield* host.update(open, {
          title: 'Refunds, rate-limited',
          description: 'Refunds go through the limiter, as charges do.',
          close: true,
          milestone: { id: '41', name: 'Q4 launch' },
          estimate: 3,
          type: { id: 'incident', name: 'Incident' },
          due: '2025-11-30',
          labels: {
            add: [
              { id: 'type::bug', name: 'type::bug' },
              { id: 'docs', name: 'docs' },
            ],
            remove: [{ id: 'payments', name: 'payments' }],
          },
        })
        assert.deepStrictEqual([changed.status, changed.title], [{ name: 'Closed', category: 'done' }, 'Refunds, rate-limited'])
        assert.deepStrictEqual(sent[0]?.body, {
          title: 'Refunds, rate-limited',
          description: 'Refunds go through the limiter, as charges do.',
          state_event: 'close',
          milestone_id: 41,
          weight: 3,
          issue_type: 'incident',
          due_date: '2025-11-30',
          add_labels: 'type::bug,docs',
          remove_labels: 'payments',
        })
        assert.lengthOf(sent, 1)
      }),
    )

    it.effect('puts people on it and takes them off, from who is on it now, leaving the others', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([
          // Someone else was put on it since Althar read it.
          ['GET', `${AT}/issues/231`, { json: issue({ assignees: [user(5, 'you'), user(7, 'ana')] }) }],
          ['PUT', `${AT}/issues/231`, { json: issue() }],
        ])
        yield* host.update(open, { assignee: { add: [{ id: '6', name: 'Sam Rivera' }], remove: [{ id: '5', name: 'You Person' }] } })
        // Those added first: GitLab's free tier keeps only the first.
        assert.deepStrictEqual(
          sent.map((one) => [one.method, one.body]),
          [
            ['GET', undefined],
            ['PUT', { assignee_ids: [6, 7] }],
          ],
        )
        // Adding one already on it, and taking off everyone it has, leaves no one: 0 says so.
        yield* host.update(open, {
          assignee: {
            add: [{ id: '5', name: 'You Person' }],
            remove: [
              { id: '5', name: 'You Person' },
              { id: '7', name: 'ana' },
            ],
          },
        })
        assert.deepStrictEqual(sent[3]?.body, { assignee_ids: [0] })
      }),
    )

    it.effect('takes its assignees and milestone off with 0, its weight and due day with null, and reopens it', () =>
      Effect.gen(function* () {
        const { host, sent } = gitlab([['PUT', `${AT}/issues/231`, { json: issue() }]])
        yield* host.update(open, { status: { id: 'reopen', name: 'Open' }, assignee: null, milestone: null, estimate: null, due: null })
        assert.deepStrictEqual(sent[0]?.body, {
          state_event: 'reopen',
          assignee_ids: [0],
          milestone_id: 0,
          weight: null,
          due_date: null,
        })
        // Everyone off needs no read of who is on it.
        assert.lengthOf(sent, 1)
      }),
    )
  })
})

describe('GitLab’s pictures', () => {
  const picture = { bytes: Uint8Array.of(137, 80, 78, 71), name: 'say "cheese".png', mediaType: 'image/png' }

  it.effect('uploads one to the project, as a form, served from the project’s own page', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'POST',
          `${PROJECT}/uploads`,
          {
            status: 201,
            json: {
              alt: 'say -cheese-',
              url: '/uploads/66dbcd21ec5d24ed6ea225176098d52b/say_-cheese-.png',
              full_path: '/-/project/34675721/uploads/66dbcd21ec5d24ed6ea225176098d52b/say_-cheese-.png',
              markdown: '![say -cheese-](/uploads/66dbcd21ec5d24ed6ea225176098d52b/say_-cheese-.png)',
            },
          },
        ],
      ])
      assert.isTrue(host.capabilities.pictures)
      const url = yield* host.uploadPicture?.(repository, picture) ?? Effect.die('none')
      assert.strictEqual(url, 'https://gitlab.com/meridian/payments/api/uploads/66dbcd21ec5d24ed6ea225176098d52b/say_-cheese-.png')
      const [asked] = sent
      const boundary = /boundary=(.+)$/.exec(asked?.headers['content-type'] ?? '')?.[1] ?? ''
      assert.match(asked?.headers['content-type'] ?? '', /^multipart\/form-data; boundary=althar-[0-9a-f]{24}$/)
      const form = new TextDecoder().decode(asked?.bytes)
      assert.include(
        form,
        `--${boundary}\r\nContent-Disposition: form-data; name="file"; filename="say -cheese-.png"\r\nContent-Type: image/png\r\n\r\n`,
      )
      assert.isTrue(form.endsWith(`\r\n--${boundary}--\r\n`))
    }),
  )

  it.effect('never takes an address elsewhere for one', () =>
    Effect.gen(function* () {
      const { host } = gitlab([['POST', `${PROJECT}/uploads`, { status: 201, json: { url: 'https://example.com/a.png' } }]])
      const failed = yield* Effect.flip(host.uploadPicture?.(repository, picture) ?? Effect.die('none'))
      assert.strictEqual(failed.reason, 'invalid_response')
    }),
  )

  it.effect('writes a note in the conversation anew', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['PUT', `${PROJECT}/merge_requests/12/notes/301`, { json: note(301, user(5, 'you'), 'Again', '2026-10-31T12:00:00Z') }],
      ])
      const edited = yield* host.editComment?.(repository, 12, '301', 'Again') ?? Effect.die('none')
      assert.deepStrictEqual(sent[0]?.body, { body: 'Again' })
      assert.strictEqual(edited.id, '301')
      assert.strictEqual(edited.body, 'Again')
      assert.isNull(edited.threadId)
    }),
  )
})

describe('GitLab opening a closed merge request again, and running a pipeline’s jobs', () => {
  it.effect('opens a closed one, leaves an open one as it is, and says a merged one can’t be', () =>
    Effect.gen(function* () {
      assert.isTrue(gitlab([]).host.capabilities.reopen)
      assert.isTrue(gitlab([]).host.capabilities.rerun)
      const { host, sent } = gitlab([
        ['GET', `${PROJECT}/merge_requests/12`, { json: request({ state: 'closed' }) }],
        ['PUT', `${PROJECT}/merge_requests/12`, { json: request({ state: 'opened' }) }],
      ])
      assert.strictEqual((yield* host.reopenChange(repository, change)).state, 'open')
      assert.deepStrictEqual(sent.find((one) => one.method === 'PUT')?.body, { state_event: 'reopen' })
      const open = gitlab([['GET', `${PROJECT}/merge_requests/12`, { json: request() }]])
      assert.strictEqual((yield* open.host.reopenChange(repository, change)).state, 'open')
      assert.isFalse(open.sent.some((one) => one.method === 'PUT'))
      const merged = gitlab([['GET', `${PROJECT}/merge_requests/12`, { json: request({ state: 'merged' }) }]])
      assert.deepInclude(yield* Effect.flip(merged.host.reopenChange(repository, change)), { reason: 'rejected' })
      assert.isFalse(merged.sent.some((one) => one.method === 'PUT'))
    }),
  )
})

describe('GitLab bringing a merge request’s branch up to date', () => {
  const MR = `${PROJECT}/merge_requests/12`
  const merging = (routes: ReadonlyArray<Route>, merge: NonNullable<Parameters<typeof makeGitLab>[0]['merge']>) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: makeGitLab({
        fetch,
        apiUrl: `${API}/`,
        webUrl: 'https://gitlab.com/',
        credential: Effect.succeed({ kind: 'bearer', token: 'glpat-t' }),
        merge,
      }),
      sent,
    }
  }
  const sha = 'a4f0330b1b8cfb0a3392696524005025d3342099'
  const seen = (into: Array<string>) => (merge: Parameters<NonNullable<Parameters<typeof makeGitLab>[0]['merge']>>[0]) => {
    into.push(`${merge.into.target.url} ${merge.into.branch}@${merge.into.head} <- ${merge.from.branch}`)
    return Effect.succeed({ outcome: 'updated', head: 'merged' } as const)
  }

  it.effect('merges the target in a copy and pushes it plainly, signed in as GitLab’s git is, and never calls its rebase', () =>
    Effect.gen(function* () {
      const calls: Array<string> = []
      const { host, sent } = merging([['GET', MR, { json: request() }]], seen(calls))
      assert.deepStrictEqual(yield* host.updateBranch(repository, change, { expectedHead: sha }), { outcome: 'updated', head: 'merged' })
      assert.deepStrictEqual(calls, [`https://gitlab.com/meridian/payments/api.git althar/mer-231@${sha} <- main`])
      assert.deepStrictEqual(
        sent.map((one) => `${one.method} ${one.url}`),
        [`GET ${MR}`],
      )
    }),
  )

  it.effect('pushes a fork’s branch to the fork, and passes on what the fork’s refusal says', () =>
    Effect.gen(function* () {
      const { host } = merging(
        [
          ['GET', MR, { json: request({ source_project_id: 99, target_project_id: 34675721 }) }],
          [
            'GET',
            `${API}/projects/99`,
            { json: { id: 99, path_with_namespace: 'stranger/api', web_url: 'https://gitlab.com/stranger/api' } },
          ],
        ],
        (merge) =>
          Effect.succeed(
            merge.into.target.url.includes('stranger/api')
              ? { outcome: 'refused', message: 'remote: You are not allowed to push code to this project.' }
              : { outcome: 'updated', head: 'wrong' },
          ),
      )
      assert.deepStrictEqual(yield* host.updateBranch(repository, change, { expectedHead: sha }), {
        outcome: 'no_access',
        reason: 'remote: You are not allowed to push code to this project.',
      })
    }),
  )

  it.effect('says a fork that is gone has no branch, and leaves a moved branch or a closed request', () =>
    Effect.gen(function* () {
      const never = () => Effect.die('merged')
      const gone = merging(
        [
          ['GET', MR, { json: request({ source_project_id: 99, target_project_id: 34675721 }) }],
          ['GET', `${API}/projects/99`, { status: 404, json: { message: '404 Project Not Found' } }],
        ],
        never,
      )
      assert.strictEqual((yield* gone.host.updateBranch(repository, change, { expectedHead: sha })).outcome, 'no_access')
      const moved = merging([['GET', MR, { json: request({ sha: 'newer' }) }]], never)
      assert.deepStrictEqual(yield* moved.host.updateBranch(repository, change, { expectedHead: sha }), { outcome: 'moved', head: 'newer' })
      const closed = merging([['GET', MR, { json: request({ state: 'closed' }) }]], never)
      assert.deepInclude(yield* Effect.flip(closed.host.updateBranch(repository, change, { expectedHead: sha })), { reason: 'rejected' })
    }),
  )
})

describe('GitLab’s projects, for cloning one or making one', () => {
  const LISTED = `${API}/projects?membership=true&order_by=last_activity_at&sort=desc&per_page=100&page=`
  const GRAPHQL = 'https://gitlab.com/api/graphql'
  const reached = (path: string, overrides: Record<string, unknown> = {}) => ({
    id: 1,
    path_with_namespace: path,
    description: null,
    visibility: 'public',
    last_activity_at: '2026-10-07T16:41:00.548Z',
    web_url: `https://gitlab.com/${path}`,
    archived: false,
    repository_access_level: 'enabled',
    ...overrides,
  })
  const creatable = (nodes: ReadonlyArray<unknown>, endCursor: string | null = null) => ({
    json: { data: { currentUser: { groups: { nodes, pageInfo: { hasNextPage: endCursor !== null, endCursor } } } } },
  })
  const made = (path: string) => ({
    id: 77,
    path_with_namespace: path,
    default_branch: null,
    web_url: `https://gitlab.com/${path}`,
    merge_method: 'merge',
    squash_option: 'default_off',
  })

  it.effect('lists every project the account is a member of, last active first, page after page, as each says it is', () =>
    Effect.gen(function* () {
      const full = Array.from({ length: 100 }, (_, at) => reached(`meridian/repo-${at}`))
      const { host, sent } = gitlab([
        ['GET', `${LISTED}1`, { json: full }],
        [
          'GET',
          `${LISTED}2`,
          {
            json: [
              reached('meridian/payments/api', { description: 'Refunds', visibility: 'private' }),
              reached('meridian/handbook', { description: '', visibility: 'internal', archived: true, last_activity_at: null }),
              // Its repository turned off: nothing to clone.
              reached('meridian/wiki-only', { repository_access_level: 'disabled' }),
            ],
          },
        ],
      ])
      const found = yield* host.repositories()
      assert.lengthOf(found, 102)
      assert.deepStrictEqual(found[0], {
        path: ['meridian', 'repo-0'],
        description: null,
        private: false,
        pushedAt: '2026-10-07T16:41:00.548Z',
        webUrl: 'https://gitlab.com/meridian/repo-0',
        archived: false,
      })
      assert.deepStrictEqual(found.slice(-2), [
        {
          path: ['meridian', 'payments', 'api'],
          description: 'Refunds',
          private: true,
          pushedAt: '2026-10-07T16:41:00.548Z',
          webUrl: 'https://gitlab.com/meridian/payments/api',
          archived: false,
        },
        // Internal is seen only by those signed in to the server: private, as far as cloning goes.
        {
          path: ['meridian', 'handbook'],
          description: null,
          private: true,
          pushedAt: null,
          webUrl: 'https://gitlab.com/meridian/handbook',
          archived: true,
        },
      ])
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('says the account first, where it may make projects, then each group GitLab lets it make one in, every page', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', `${API}/user`, { json: user(5, 'you', { can_create_project: true }) }],
        [
          'POST',
          GRAPHQL,
          (request) =>
            (request.body as { variables: { after: string | null } }).variables.after === null
              ? creatable([{ fullPath: 'meridian', fullName: 'Meridian' }, null], 'c1')
              : creatable([{ fullPath: 'meridian/payments', fullName: 'Meridian / Payments' }]),
        ],
      ])
      assert.deepStrictEqual(yield* host.owners(), [
        { id: 'you', name: 'You Person', kind: 'user' },
        { id: 'meridian', name: 'Meridian', kind: 'group' },
        { id: 'meridian/payments', name: 'Meridian / Payments', kind: 'group' },
      ])
      const asked = sent.filter((request) => request.method === 'POST')
      assert.lengthOf(asked, 2)
      assert.match(JSON.stringify(asked[0]?.body), /permissionScope: CREATE_PROJECTS/)
      // One the server keeps from making projects of its own makes none.
      const kept = gitlab([
        ['GET', `${API}/user`, { json: user(5, 'you', { can_create_project: false }) }],
        ['POST', GRAPHQL, creatable([])],
      ])
      assert.deepStrictEqual(yield* kept.host.owners(), [])
    }),
  )

  it.effect('makes an empty project of the account’s own, or in a group found by its full path', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        [
          'POST',
          `${API}/projects`,
          (request) => ({
            status: 201,
            json: made((request.body as { namespace_id?: number }).namespace_id === undefined ? 'you/atlas' : 'meridian/payments/atlas'),
          }),
        ],
        ['GET', `${API}/namespaces/meridian%2Fpayments`, { json: { id: 41, kind: 'group', full_path: 'meridian/payments' } }],
      ])
      assert.deepStrictEqual(
        yield* host.createRepository({
          owner: { id: 'you', name: 'You Person', kind: 'user' },
          name: 'Atlas',
          private: true,
          description: 'Maps',
        }),
        {
          id: '77',
          path: ['you', 'atlas'],
          // Empty, it has no default branch yet.
          defaultBranch: 'main',
          webUrl: 'https://gitlab.com/you/atlas',
          canPush: true,
          merges: ['merge', 'squash'],
          parent: null,
        },
      )
      assert.deepStrictEqual(sent[0]?.body, { name: 'Atlas', visibility: 'private', description: 'Maps', initialize_with_readme: false })
      const grouped = yield* host.createRepository({
        owner: { id: 'meridian/payments', name: 'Meridian / Payments', kind: 'group' },
        name: 'Atlas',
        private: false,
      })
      assert.deepStrictEqual(grouped.path, ['meridian', 'payments', 'atlas'])
      assert.deepStrictEqual(
        sent.slice(1).map((request) => [request.method, request.url, request.body]),
        [
          ['GET', `${API}/namespaces/meridian%2Fpayments`, undefined],
          ['POST', `${API}/projects`, { name: 'Atlas', namespace_id: 41, visibility: 'public', initialize_with_readme: false }],
        ],
      )
    }),
  )

  it.effect('refuses a name taken, in GitLab’s words, and a group the account may not make one in', () =>
    Effect.gen(function* () {
      const you = { id: 'you', name: 'You Person', kind: 'user' } as const
      const { host } = gitlab([
        [
          'POST',
          `${API}/projects`,
          { status: 400, json: { message: { name: ['has already been taken'], path: ['has already been taken'], limit_reached: [] } } },
        ],
      ])
      assert.deepInclude(yield* Effect.flip(host.createRepository({ owner: you, name: 'api', private: true })), {
        reason: 'rejected',
        status: 400,
        message: 'name has already been taken; path has already been taken',
      })
      const group = { id: 'meridian', name: 'Meridian', kind: 'group' } as const
      const refusing = gitlab([
        ['GET', `${API}/namespaces/meridian`, { json: { id: 9 } }],
        ['POST', `${API}/projects`, { status: 403, json: { message: '403 Forbidden' } }],
      ])
      assert.deepInclude(yield* Effect.flip(refusing.host.createRepository({ owner: group, name: 'atlas', private: true })), {
        reason: 'forbidden',
      })
      // A group GitLab hides from the account is one it may not make a project in: nothing is made.
      const hidden = gitlab([['GET', `${API}/namespaces/meridian`, { status: 404, json: { message: '404 Namespace Not Found' } }]])
      assert.deepInclude(yield* Effect.flip(hidden.host.createRepository({ owner: group, name: 'atlas', private: true })), {
        reason: 'forbidden',
      })
      assert.isFalse(hidden.sent.some((request) => request.method === 'POST'))
    }),
  )
})

describe('GitLab, where it says little', () => {
  const MR = `${PROJECT}/merge_requests/12`
  const NONE = 'https://gitlab.com/api/graphql'

  it.effect('says a merge train it doesn’t know the status of, one that didn’t answer, and one with no pipeline yet', () =>
    Effect.gen(function* () {
      const on = (train: Route[2]) =>
        gitlab([
          ['GET', MR, { json: request({ draft: false }) }],
          ['GET', `${PROJECT}/merge_trains/merge_requests/12`, train],
        ]).host.change(repository, 12, { queue: true })
      assert.strictEqual((yield* on({ json: { status: 'resting' } })).queueError, 'GitLab reported an unknown merge-train status: resting')
      assert.include((yield* on({ json: { state: 1 } })).queueError, "couldn't read the merge train (invalid_response")
      assert.deepInclude(yield* on({ json: { status: 'idle' } }), { queued: true, leftQueue: null, queueSha: null })
      const again = gitlab([
        ['GET', MR, { json: request({ draft: false }) }],
        ['GET', `${PROJECT}/merge_trains/merge_requests/12`, { status: 404 }],
        [
          'GET',
          `${MR}/pipelines?per_page=100`,
          {
            json: [
              { id: 7, sha: 'older', ref: 'refs/merge-requests/12/train', status: 'failed' },
              { id: 9, sha: 'newer', ref: 'refs/merge-requests/12/train', status: 'success' },
            ],
          },
        ],
      ])
      assert.deepInclude(yield* again.host.change(repository, 12, { queue: true }), { queued: false, leftQueue: null, queueSha: 'newer' })
    }),
  )

  it.effect('reads a merge request with no author, no diff and a fork that is gone, and one that merged by no commit', () =>
    Effect.gen(function* () {
      const reading = (more: Record<string, unknown>) =>
        gitlab([
          ['GET', MR, { json: request(more) }],
          ['DELETE', /branches/, { status: 404 }],
        ])
      const orphan = { author: null, source_project_id: null, target_project_id: 34675721 }
      assert.deepInclude(yield* reading(orphan).host.changeToReview(repository, 12), {
        fork: [],
        baseSha: null,
        member: false,
        author: null,
      })
      const merged = yield* reading({ state: 'merged', sha: null, merge_commit_sha: null, squash_commit_sha: null }).host.change(
        repository,
        12,
      )
      assert.isNull(merged.mergeCommit)
      // A fork that is gone took its branch along; one already deleted is as it was asked to be.
      const gone = reading({ ...orphan, state: 'closed' })
      yield* gone.host.deleteBranch(repository, change)
      assert.isFalse(gone.sent.some((one) => one.method === 'DELETE'))
      const deleted = reading({ state: 'closed' })
      yield* deleted.host.deleteBranch(repository, change)
      assert.isTrue(deleted.sent.some((one) => one.method === 'DELETE'))
    }),
  )

  it.effect('has nothing of a merge request with no head, and puts one on a train without it', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', MR, { json: request() }],
        ['POST', `${PROJECT}/merge_trains/merge_requests/12`, { json: [] }],
      ])
      const headless = { ...change, headSha: null }
      assert.isFalse(yield* host.contains!(repository, headless, 'abc'))
      assert.lengthOf(sent, 0)
      yield* host.enqueue!(repository, headless)
      assert.notProperty(sent[0]?.body as object, 'sha')
      // Moved since it was read: nothing is merged, in a copy or otherwise.
      assert.strictEqual((yield* host.updateBranch(repository, change, { expectedHead: 'moved' })).outcome, 'moved')
    }),
  )

  it.effect('keeps an older server’s draft a draft as it gives it another title', () =>
    Effect.gen(function* () {
      for (const [given, title] of [
        [{ draft: undefined }, 'Draft: Renamed'],
        [{ draft: undefined, work_in_progress: undefined }, 'Renamed'],
      ] as const) {
        const { host, sent } = gitlab([
          ['GET', MR, { json: request(given) }],
          ['PUT', MR, { json: request() }],
        ])
        yield* host.editChange(repository, change, { title: 'Renamed' })
        assert.deepStrictEqual(sent.at(-1)?.body, { title })
      }
    }),
  )

  it.effect('needs what it can read of its rules, its approvals and reviewers left out where they can’t be', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        ['GET', PROJECT, { json: {} }],
        ['GET', `${MR}?include_diverged_commits_count=true`, { json: { detailed_merge_status: 'not_approved' } }],
        ['GET', /\/(approvals|approval_state|reviewers)$/, { status: 403 }],
      ])
      assert.deepStrictEqual(yield* host.mergeRules!(repository, change), {
        requiredChecks: null,
        needs: [{ kind: 'approvals', state: 'unmet' }],
      })
    }),
  )

  it.effect('reads statuses page after page, one with no page of its own', () =>
    Effect.gen(function* () {
      const status = (id: number) => ({ id, name: `ci ${id}`, status: 'success', sha: 'abc' })
      const { host } = gitlab([
        [
          'GET',
          `${PROJECT}/repository/commits/abc/statuses?per_page=100&page=1`,
          { json: Array.from({ length: 100 }, (_, n) => status(n)) },
        ],
        ['GET', `${PROJECT}/repository/commits/abc/statuses?per_page=100&page=2`, { json: [status(100)] }],
        ['GET', /\/pipelines\?sha=/, { json: [] }],
        ['GET', `${PROJECT}/repository/commits/abc/merge_requests`, { json: [] }],
      ])
      const checks = yield* host.checks(repository, 'abc')
      assert.lengthOf(checks, 101)
      assert.isNull(checks[100]?.url)
    }),
  )

  it.effect('offers people by their user names, page after page, and finds the account’s own issues by number', () =>
    Effect.gen(function* () {
      const AT = `${API}/projects/meridian%2Fweb`
      const people = (from: number, count: number) => Array.from({ length: count }, (_, n) => ({ id: from + n, username: `u${from + n}` }))
      const issue = (iid: number, username: string) => ({
        id: iid,
        iid,
        title: 'An issue',
        description: null,
        state: 'opened',
        web_url: `https://gitlab.com/meridian/web/-/issues/${iid}`,
        updated_at: '2026-10-07T16:41:00.548Z',
        labels: [],
        assignees: [user(iid, username)],
      })
      const { host } = gitlab([
        ['GET', `${AT}/members/all?per_page=100&page=1`, { json: people(1, 100) }],
        ['GET', `${AT}/members/all?per_page=100&page=2`, { json: people(101, 1) }],
        ['GET', `${API}/user`, { json: user(1, 'you') }],
        ['GET', `${AT}/issues/1`, { json: issue(1, 'you') }],
        ['GET', `${AT}/issues/2`, { json: issue(2, 'ana') }],
      ])
      const choices = yield* host.choicesIn('meridian/web', 'assignee')
      assert.lengthOf(choices, 101)
      assert.deepStrictEqual(choices[100], { id: '101', name: 'u101', also: ['u101'] })
      const found = yield* host.find({ state: 'open', mine: true, keys: ['meridian/web#1', 'meridian/web#2'], limit: 5 })
      assert.deepStrictEqual(
        found.issues.map((one) => [one.ref, one.createdAt, one.type]),
        [['meridian/web#1', undefined, null]],
      )
    }),
  )

  it.effect('reads an issue again where a change has nothing in it, and says a group it couldn’t ask about', () =>
    Effect.gen(function* () {
      const AT = `${API}/projects/meridian%2Fweb`
      const answer = {
        id: 1,
        iid: 1,
        title: 'An issue',
        description: null,
        state: 'opened',
        web_url: 'https://gitlab.com/meridian/web/-/issues/1',
        updated_at: '2026-10-07T16:41:00.548Z',
        labels: [],
      }
      const { host, sent } = gitlab([
        ['GET', `${AT}/issues/1`, { json: answer }],
        ['GET', `${API}/namespaces/meridian`, { status: 502, json: { message: 'Down' } }],
        ['POST', NONE, { json: { data: { currentUser: null } } }],
        ['GET', `${API}/user`, { json: { username: 'you' } }],
      ])
      const issue = yield* host.issue('meridian/web#1')
      yield* host.update(issue, {})
      assert.isTrue(sent.every((one) => one.method === 'GET'))
      const group = { id: 'meridian', name: 'Meridian', kind: 'group' } as const
      assert.strictEqual((yield* Effect.flip(host.createRepository({ owner: group, name: 'atlas', private: true }))).reason, 'unreachable')
      assert.deepStrictEqual(yield* host.owners(), [{ id: 'you', name: 'you', kind: 'user' }])
    }),
  )
})
