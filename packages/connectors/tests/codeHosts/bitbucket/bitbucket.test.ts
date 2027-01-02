import { assert, describe, it } from '@effect/vitest'
import { Effect, Logger } from 'effect'

import type { ChangeRequest, Repository } from '../../../src/model/model'
import { type Route, stubFetch } from '../../stub'
import { dataCenter as dc, iso, makeBitbucketCloud, mergesOf, slugOf, statusState, strategyOf } from '../../held'

/*
 * Bitbucket Cloud's answers are recorded from public repositories on
 * bitbucket.org (atlassian/atlassian-connect-express and
 * atlassian/aws-s3-deploy, 7 October 2026), trimmed; what needs an account
 * (the account, its permission, writes) follows the API's own reference.
 * Data Center has no public instance: its answers follow the examples of its
 * REST reference.
 */

const CLOUD = 'https://api.bitbucket.org/2.0'
const ACE = `${CLOUD}/repositories/atlassian/atlassian-connect-express`
const PR = `${ACE}/pullrequests/552`

const ace: Repository = {
  id: '{47b154f6-a82d-4e03-99ce-44fb75b4827c}',
  path: ['atlassian', 'atlassian-connect-express'],
  defaultBranch: 'master',
  webUrl: 'https://bitbucket.org/atlassian/atlassian-connect-express',
  canPush: true,
  // The repository's own choice, a merge commit, first.
  merges: ['merge', 'squash', 'rebase'],
  parent: null,
}

/** A pull request as Althar last saw it. */
const changeNumbered = (number: number): ChangeRequest => ({
  id: String(number),
  number,
  title: '',
  body: '',
  url: '',
  state: 'open',
  draft: false,
  source: 'feature',
  target: 'master',
  headSha: 'abc',
  author: null,
  additions: null,
  deletions: null,
  changedFiles: null,
  updatedAt: '',
})

const cloud = (routes: ReadonlyArray<Route>, kind: 'basic' | 'bearer' = 'basic') => {
  const { fetch, sent } = stubFetch(routes)
  return {
    host: makeBitbucketCloud({
      fetch,
      apiUrl: CLOUD,
      webUrl: 'https://bitbucket.org',
      credential: Effect.succeed(kind === 'basic' ? { kind, user: 'you@meridian.dev', token: 'ATATT3x' } : { kind, token: 'ATCTT3x' }),
    }),
    sent,
  }
}

const vincent = {
  display_name: 'Vincent Nguyen',
  type: 'user',
  uuid: '{8921678d-cc20-474a-b7e3-8c6ff3b1a140}',
  account_id: '712020:cf50c3cb-714f-4214-be27-f5bace22a1f9',
  nickname: 'Vincent Nguyen',
}
const mitch = { display_name: 'Mitchell Mc Cue', type: 'user', uuid: '{64d8d852-4dda-429a-bb5e-7fe9ae157223}', nickname: 'Mitch McCue' }
const rovo = { display_name: 'Rovo Dev', type: 'app_user', uuid: '{84d3c1be-f829-4e0c-b305-1c11a143484a}', nickname: null }

const pull = (overrides: Record<string, unknown> = {}) => ({
  type: 'pullrequest',
  id: 552,
  title: 'ONECLOUD-13657/add on settings',
  description: '## Notes for Atlassian Maintainers:\n\nThis is a public repo.',
  state: 'OPEN',
  draft: true,
  source: {
    branch: { name: 'ONECLOUD-13657/add-on-settings', sync_strategies: ['merge_commit', 'rebase'] },
    commit: { hash: '7f9d4e6279c8', type: 'commit' },
    repository: { type: 'repository', full_name: 'atlassian/atlassian-connect-express' },
  },
  destination: {
    branch: { name: 'master' },
    commit: { hash: 'd00fcf783635', type: 'commit' },
    repository: { type: 'repository', full_name: 'atlassian/atlassian-connect-express' },
  },
  author: vincent,
  reviewers: [
    { display_name: 'Serena Wang', type: 'user', uuid: '{382024ee-9961-4359-ae8f-b48b42f0432a}', nickname: 'Serena Wang' },
    mitch,
  ],
  close_source_branch: false,
  links: { html: { href: 'https://bitbucket.org/atlassian/atlassian-connect-express/pull-requests/552' } },
  created_on: '2025-08-21T07:23:15.940561+00:00',
  updated_on: '2025-08-22T07:42:42.339018+00:00',
  ...overrides,
})

// Recorded again on 7 October 2026, with the strategy the repository chose.
const master = {
  name: 'master',
  type: 'branch',
  merge_strategies: ['merge_commit', 'squash', 'fast_forward', 'squash_fast_forward', 'rebase_fast_forward', 'rebase_merge'],
  default_merge_strategy: 'merge_commit',
}

describe('Bitbucket Cloud as a code host', () => {
  it.effect('says who it is signed in as, with the account’s email and its API token', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([['GET', `${CLOUD}/user`, { json: { ...vincent, account_status: 'active' } }]])
      assert.deepStrictEqual(yield* host.account, { id: vincent.uuid, login: 'Vincent Nguyen', name: 'Vincent Nguyen' })
      assert.strictEqual(sent[0]?.headers.authorization, `Basic ${Buffer.from('you@meridian.dev:ATATT3x').toString('base64')}`)
      assert.deepStrictEqual(host.words, { noun: 'pull request', short: 'PR', prefix: '#' })
    }),
  )

  it.effect('reads a pull request for review and refuses self-approval before posting', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', PR, { json: pull() }],
        ['GET', `${CLOUD}/workspaces/atlassian/members/${encodeURIComponent(vincent.uuid)}`, { json: {} }],
        ['GET', `${CLOUD}/user`, { json: vincent }],
      ])
      assert.isTrue(host.capabilities.reviews)
      assert.deepInclude(yield* host.changeToReview(ace, 552), { member: true, fork: null, baseSha: 'd00fcf783635' })
      const posted = yield* Effect.flip(host.postReview(ace, 552, { event: 'approve', body: 'b', commit: null, comments: [] }))
      assert.strictEqual(posted.reason, 'rejected')
      assert.isTrue(sent.every((one) => one.method === 'GET'))
    }),
  )

  it.effect('reads a repository: its main branch, whether the account may push, and how it merges', () =>
    Effect.gen(function* () {
      const repository = {
        type: 'repository',
        uuid: ace.id,
        full_name: 'atlassian/atlassian-connect-express',
        name: 'atlassian-connect-express',
        is_private: false,
        mainbranch: { name: 'master', type: 'branch' },
        links: { html: { href: ace.webUrl }, clone: [{ name: 'https', href: `${ace.webUrl}.git` }] },
      }
      const permission = (full: string, level: string) => ({
        type: 'repository_permission',
        repository: { type: 'repository', full_name: full, name: 'atlassian-connect-express' },
        permission: level,
      })
      const { host, sent } = cloud([
        ['GET', ACE, { json: repository }],
        [
          'GET',
          `${CLOUD}/user/workspaces/atlassian/permissions/repositories?q=repository.name%20%3D%20%22atlassian-connect-express%22`,
          // Another workspace's repository of the same name isn't this one.
          { json: { values: [permission('meridian/atlassian-connect-express', 'admin'), permission(repository.full_name, 'write')] } },
        ],
        ['GET', `${ACE}/refs/branches/master`, { json: master }],
        [
          'GET',
          `${CLOUD}/repositories/meridian/empty`,
          {
            json: {
              ...repository,
              full_name: 'meridian/empty',
              name: 'empty',
              mainbranch: null,
              parent: { type: 'repository', full_name: 'atlassian/atlassian-connect-express' },
            },
          },
        ],
        ['GET', /\/user\/workspaces\/meridian\/permissions\/repositories/, { json: { values: [permission('meridian/empty', 'read')] } }],
      ])
      assert.deepStrictEqual(yield* host.repository(['atlassian', 'atlassian-connect-express']), ace)
      assert.deepStrictEqual(
        sent.map((request) => request.method),
        ['GET', 'GET', 'GET'],
      )
      // Empty, it has no main branch to merge into yet; read only, it can't be pushed to.
      const empty = yield* host.repository(['meridian', 'empty'])
      assert.deepInclude(empty, { defaultBranch: 'main', canPush: false, merges: [] })
      // A fork says the repository it was forked from.
      assert.deepStrictEqual(empty.parent, { path: ['atlassian', 'atlassian-connect-express'] })
      // A token that may not ask for its permission reads as one that can't push, and the repository is still read.
      const unasked = cloud([
        ['GET', ACE, { json: repository }],
        [
          'GET',
          /\/permissions\/repositories/,
          {
            status: 403,
            json: {
              type: 'error',
              error: {
                message: 'Your credentials lack one or more required privilege scopes.',
                detail: { granted: ['account'], required: ['repository'] },
              },
            },
          },
        ],
        ['GET', `${ACE}/refs/branches/master`, { json: master }],
      ])
      assert.deepStrictEqual(yield* unasked.host.repository(['atlassian', 'atlassian-connect-express']), { ...ace, canPush: false })
    }),
  )

  it('merges the way the repository chose, or else in Althar’s order of the ways a branch allows', () => {
    assert.deepStrictEqual(mergesOf(master.merge_strategies, master.default_merge_strategy), ['merge', 'squash', 'rebase'])
    assert.deepStrictEqual(mergesOf(['squash', 'fast_forward'], 'fast_forward'), ['rebase', 'squash'])
    // A choice the branch doesn't allow, or none, leaves Althar's order.
    assert.deepStrictEqual(mergesOf(['squash'], 'merge_commit'), ['squash'])
    assert.deepStrictEqual(mergesOf(master.merge_strategies), ['squash', 'merge', 'rebase'])
    assert.deepStrictEqual(mergesOf(['fast_forward', 'rebase_merge'], null), ['merge', 'rebase'])
    assert.deepStrictEqual(mergesOf([]), [])
    assert.strictEqual(strategyOf(master.merge_strategies, master.default_merge_strategy), 'merge_commit')
    assert.strictEqual(strategyOf(['squash'], 'merge_commit'), 'squash')
    assert.strictEqual(strategyOf(master.merge_strategies), 'squash')
    assert.strictEqual(strategyOf(['squash_fast_forward', 'merge_commit']), 'squash_fast_forward')
    assert.strictEqual(strategyOf(['fast_forward', 'rebase_fast_forward']), 'rebase_fast_forward')
    assert.isUndefined(strategyOf(['octopus']))
    // One Bitbucket adds later is still the repository's to choose.
    assert.strictEqual(strategyOf(['octopus'], 'octopus'), 'octopus')
  })

  it.effect('finds the open pull request from a branch of this repository, drafts too', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', /pullrequests\?q=source\.branch\.name%20%3D%20%22ONECLOUD-13657%2Fadd-on-settings%22/, { json: { values: [pull()] } }],
        ['GET', /pullrequests\?q=/, { json: { values: [], pagelen: 10, size: 0 } }],
      ])
      assert.deepStrictEqual(yield* host.findChange(ace, 'ONECLOUD-13657/add-on-settings'), {
        id: `${ace.id}:552`,
        number: 552,
        title: 'ONECLOUD-13657/add on settings',
        body: '## Notes for Atlassian Maintainers:\n\nThis is a public repo.',
        url: 'https://bitbucket.org/atlassian/atlassian-connect-express/pull-requests/552',
        state: 'open',
        draft: true,
        source: 'ONECLOUD-13657/add-on-settings',
        target: 'master',
        headSha: '7f9d4e6279c8',
        author: { id: vincent.uuid, login: 'Vincent Nguyen', name: 'Vincent Nguyen', bot: false },
        additions: null,
        deletions: null,
        changedFiles: null,
        updatedAt: '2025-08-22T07:42:42.339Z',
        headRepository: null,
      })
      assert.strictEqual(
        decodeURIComponent(new URL(sent[0]?.url ?? '').searchParams.get('q') ?? ''),
        'source.branch.name = "ONECLOUD-13657/add-on-settings" AND source.repository.full_name = "atlassian/atlassian-connect-express" AND state = "OPEN"',
      )
      assert.isNull(yield* host.findChange(ace, 'say "hi"\\'))
      assert.include(decodeURIComponent(sent[1]?.url ?? ''), 'source.branch.name = "say \\"hi\\"\\\\"')
    }),
  )

  it.effect('says the fork a pull request’s branch is on, and one that is gone', () =>
    Effect.gen(function* () {
      const source = pull().source
      const { host } = cloud([
        [
          'GET',
          /source\.branch\.name%20%3D%20%22forked%22/,
          { json: { values: [pull({ source: { ...source, repository: { type: 'repository', full_name: 'dana/ace' } } })] } },
        ],
        ['GET', /source\.branch\.name%20%3D%20%22gone%22/, { json: { values: [pull({ source: { ...source, repository: null } })] } }],
      ])
      assert.deepStrictEqual((yield* host.findChange(ace, 'forked'))?.headRepository, ['dana', 'ace'])
      assert.deepStrictEqual((yield* host.findChange(ace, 'gone'))?.headRepository, [])
    }),
  )

  it.effect('finds every pull request open from a branch, one into each branch it goes to', () =>
    Effect.gen(function* () {
      const { host } = cloud([
        [
          'GET',
          /source\.branch\.name%20%3D%20%22ONECLOUD-13657%2Fadd-on-settings%22/,
          { json: { values: [pull(), pull({ id: 553, destination: { ...pull().destination, branch: { name: 'release/0.8' } } })] } },
        ],
        ['GET', /pullrequests\?q=/, { json: { values: [] } }],
      ])
      assert.deepStrictEqual(
        (yield* host.findChanges(ace, 'ONECLOUD-13657/add-on-settings')).map((change) => [change.number, change.target]),
        [
          [552, 'master'],
          [553, 'release/0.8'],
        ],
      )
      assert.lengthOf(yield* host.findChanges(ace, 'other'), 0)
    }),
  )

  it.effect('opens a draft pull request, or adopts the one open from its branch without writing over it', () =>
    Effect.gen(function* () {
      let open = false
      const { host, sent } = cloud([
        ['GET', /pullrequests\?q=/, () => ({ json: { values: open ? [pull()] : [] } })],
        [
          'POST',
          `${ACE}/pullrequests`,
          () => {
            open = true
            return { status: 201, json: pull() }
          },
        ],
      ])
      const change = { title: 'MER-231: Rate-limit refunds', body: 'Body', source: 'althar/mer-231', target: 'master', draft: true }
      assert.strictEqual((yield* host.openChange(ace, change)).number, 552)
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, {
        title: 'MER-231: Rate-limit refunds',
        description: 'Body',
        source: { branch: { name: 'althar/mer-231' } },
        destination: { branch: { name: 'master' } },
        draft: true,
      })
      assert.strictEqual((yield* host.openChange(ace, change)).number, 552)
      assert.lengthOf(
        sent.filter((request) => request.method === 'POST'),
        1,
      )
    }),
  )

  it.effect('opens one from a fork’s branch, and finds it by the fork', () =>
    Effect.gen(function* () {
      const fork: Repository = { ...ace, id: '{fork}', path: ['you', 'atlassian-connect-express'] }
      const { host, sent } = cloud([
        ['GET', /pullrequests\?q=/, { json: { values: [] } }],
        ['POST', `${ACE}/pullrequests`, { status: 201, json: pull() }],
      ])
      const change = { title: 't', body: '', source: 'althar/mer-231', target: 'master', draft: false, from: fork }
      assert.strictEqual((yield* host.openChange(ace, change)).number, 552)
      assert.include(decodeURIComponent(sent[0]?.url ?? ''), 'source.repository.full_name = "you/atlassian-connect-express"')
      assert.deepStrictEqual((sent[1]?.body as { source: unknown } | undefined)?.source, {
        branch: { name: 'althar/mer-231' },
        repository: { full_name: 'you/atlassian-connect-express' },
      })
    }),
  )

  it.effect('adopts one opened meanwhile when Bitbucket refuses, and otherwise says why in its words', () =>
    Effect.gen(function* () {
      let asked = 0
      const raced = cloud([
        ['GET', /pullrequests\?q=/, () => ({ json: { values: (asked += 1) === 1 ? [] : [pull()] } })],
        [
          'POST',
          `${ACE}/pullrequests`,
          { status: 400, json: { type: 'error', error: { message: 'There is already a pull request open' } } },
        ],
      ])
      const change = { title: 't', body: '', source: 'ONECLOUD-13657/add-on-settings', target: 'master', draft: false }
      assert.strictEqual((yield* raced.host.openChange(ace, change)).number, 552)
      const refused = cloud([
        ['GET', /pullrequests\?q=/, { json: { values: [] } }],
        [
          'POST',
          `${ACE}/pullrequests`,
          { status: 400, json: { type: 'error', error: { message: 'source: There are no changes to be pulled', fields: {} } } },
        ],
      ])
      assert.deepInclude(yield* Effect.flip(refused.host.openChange(ace, change)), {
        reason: 'rejected',
        message: 'source: There are no changes to be pulled',
      })
    }),
  )

  it.effect('reads a pull request’s state: open, merged, declined or superseded', () =>
    Effect.gen(function* () {
      const { host } = cloud([
        ['GET', `${ACE}/pullrequests/45`, { json: pull({ id: 45, state: 'MERGED', draft: false, author: null }) }],
        ['GET', `${ACE}/pullrequests/48`, { json: pull({ id: 48, state: 'DECLINED', draft: undefined, description: null }) }],
        [
          'GET',
          `${ACE}/pullrequests/49`,
          { json: pull({ id: 49, state: 'SUPERSEDED', source: { branch: { name: 'gone' }, commit: null } }) },
        ],
      ])
      const merged = yield* host.change(ace, 45)
      assert.deepInclude(merged, { state: 'merged', author: null })
      const declined = yield* host.change(ace, 48)
      assert.deepInclude(declined, { state: 'closed', draft: false, body: '' })
      assert.deepInclude(yield* host.change(ace, 49), { state: 'closed', headSha: null })
    }),
  )

  it.effect('reads a pull request’s size from its diff’s stat, every page, and leaves it unsaid when Bitbucket won’t count', () =>
    Effect.gen(function* () {
      // Recorded from pull request 552, whose stat Bitbucket answers at the comparison it redirects to.
      const file = (path: string, added: number, removed: number, status = 'modified') => ({
        type: 'diffstat',
        status,
        lines_added: added,
        lines_removed: removed,
        old: status === 'added' ? null : { path, type: 'commit_file' },
        new: { path, type: 'commit_file' },
      })
      const second = `${ACE}/diffstat/atlassian/atlassian-connect-express:7f9d4e6279c8%0Dd00fcf783635?from_pullrequest_id=552&topic=true&page=2`
      const { host, sent } = cloud([
        ['GET', PR, { json: pull() }],
        [
          'GET',
          `${PR}/diffstat`,
          {
            json: {
              pagelen: 5,
              values: [
                file('lib/index.js', 2, 0),
                file('lib/store/dynamodb.js', 80, 7),
                file('lib/store/mongodb.js', 62, 22),
                file('lib/store/redis.js', 44, 8),
                file('lib/store/sequelize.js', 63, 6),
              ],
              page: 1,
              size: 8,
              next: second,
            },
          },
        ],
        [
          'GET',
          second,
          {
            json: {
              pagelen: 5,
              values: [file('lib/store/utils.js', 48, 1), file('lib/utils.js', 19, 0, 'added'), file('types/index.d.ts', 14, 0)],
              page: 2,
              size: 8,
            },
          },
        ],
      ])
      assert.deepInclude(yield* host.change(ace, 552), { additions: 332, deletions: 44, changedFiles: 8 })
      assert.lengthOf(sent, 3)
      const uncounted = cloud([
        ['GET', PR, { json: pull() }],
        ['GET', `${PR}/diffstat`, { status: 555, json: { type: 'error', error: { message: 'Timed out' } } }],
      ])
      assert.deepInclude(yield* uncounted.host.change(ace, 552), { additions: null, deletions: null, changedFiles: null })
      const binary = cloud([
        ['GET', PR, { json: pull() }],
        ['GET', `${PR}/diffstat`, { json: { values: [{ type: 'diffstat', status: 'modified', new: { path: 'logo.png' } }] } }],
      ])
      assert.deepInclude(yield* binary.host.change(ace, 552), { additions: 0, deletions: 0, changedFiles: 1 })
    }),
  )

  it.effect('gives a pull request another title or description, sending back the rest so reviewers and its draft stay', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', PR, { json: pull() }],
        ['PUT', PR, { json: pull({ title: 'Add-on settings', description: 'Why it changed.' }) }],
      ])
      const edited = yield* host.editChange(ace, yield* host.change(ace, 552), { title: 'Add-on settings', body: 'Why it changed.' })
      assert.strictEqual(edited.title, 'Add-on settings')
      assert.strictEqual(edited.body, 'Why it changed.')
      assert.deepStrictEqual(sent.find((request) => request.method === 'PUT')?.body, {
        title: 'Add-on settings',
        description: 'Why it changed.',
        reviewers: [{ uuid: '{382024ee-9961-4359-ae8f-b48b42f0432a}' }, { uuid: mitch.uuid }],
        close_source_branch: false,
        draft: true,
      })
      // The title alone keeps the description Bitbucket has.
      const titled = cloud([
        ['GET', PR, { json: pull({ draft: undefined, close_source_branch: undefined, reviewers: undefined }) }],
        ['PUT', PR, { json: pull({ title: 'Renamed' }) }],
      ])
      yield* titled.host.editChange(ace, yield* host.change(ace, 552), { title: 'Renamed' })
      assert.deepStrictEqual(titled.sent.find((request) => request.method === 'PUT')?.body, {
        title: 'Renamed',
        description: '## Notes for Atlassian Maintainers:\n\nThis is a public repo.',
        reviewers: [],
      })
      // A stacked change goes into another branch once the one below merges.
      const based = cloud([
        ['GET', PR, { json: pull({ draft: undefined, close_source_branch: undefined, reviewers: undefined }) }],
        ['PUT', PR, { json: pull() }],
      ])
      yield* based.host.editChange(ace, yield* host.change(ace, 552), { base: 'main' })
      assert.deepInclude(based.sent.find((request) => request.method === 'PUT')?.body, { destination: { branch: { name: 'main' } } })
      // A repository the account can only read refuses it, in Bitbucket's words.
      const refusing = cloud([
        ['GET', PR, { json: pull() }],
        ['PUT', PR, { status: 403, json: { type: 'error', error: { message: 'You do not have permission to edit this pull request.' } } }],
      ])
      assert.deepInclude(yield* Effect.flip(refusing.host.editChange(ace, yield* host.change(ace, 552), { title: 'No' })), {
        reason: 'forbidden',
        status: 403,
      })
    }),
  )

  it.effect('marks a draft ready, sending back what it has so reviewers stay', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', PR, { json: pull() }],
        ['PUT', PR, { json: pull({ draft: false }) }],
      ])
      const ready = yield* host.markReady(ace, yield* host.change(ace, 552))
      assert.isFalse(ready.draft)
      assert.deepStrictEqual(sent.find((request) => request.method === 'PUT')?.body, {
        title: 'ONECLOUD-13657/add on settings',
        description: '## Notes for Atlassian Maintainers:\n\nThis is a public repo.',
        reviewers: [{ uuid: '{382024ee-9961-4359-ae8f-b48b42f0432a}' }, { uuid: mitch.uuid }],
        close_source_branch: false,
        draft: false,
      })
      const bare = cloud([
        ['GET', PR, { json: pull({ description: null, reviewers: [{ display_name: 'Former user' }], close_source_branch: undefined }) }],
        ['PUT', PR, { json: pull({ draft: false }) }],
      ])
      yield* bare.host.markReady(ace, yield* host.change(ace, 552))
      assert.deepStrictEqual(bare.sent.find((request) => request.method === 'PUT')?.body, {
        title: 'ONECLOUD-13657/add on settings',
        description: '',
        reviewers: [],
        draft: false,
      })
    }),
  )

  it.effect('declines a pull request to close it, and deletes its branch once declined', () =>
    Effect.gen(function* () {
      let state = 'OPEN'
      const { host, sent } = cloud([
        ['GET', PR, () => ({ json: pull({ state }) })],
        [
          'POST',
          `${PR}/decline`,
          () => {
            state = 'DECLINED'
            return { json: pull({ state }) }
          },
        ],
        ['DELETE', `${ACE}/refs/branches/ONECLOUD-13657/add-on-settings`, { status: 204 }],
      ])
      const seen = yield* host.change(ace, 552)
      assert.deepInclude(yield* Effect.flip(host.deleteBranch(ace, seen)), { reason: 'rejected' })
      const closed = yield* host.closeChange(ace, seen)
      assert.strictEqual(closed.state, 'closed')
      yield* host.deleteBranch(ace, closed)
      assert.deepStrictEqual(
        sent.filter((one) => one.method !== 'GET').map((one) => `${one.method} ${one.url}`),
        [`POST ${PR}/decline`, `DELETE ${ACE}/refs/branches/ONECLOUD-13657/add-on-settings`],
      )
    }),
  )

  it.effect('merges the head it saw, in the first way the target branch allows', () =>
    Effect.gen(function* () {
      let merged = false
      const { host, sent } = cloud([
        ['GET', PR, () => ({ json: pull(merged ? { state: 'MERGED', draft: false } : { draft: false }) })],
        ['GET', `${ACE}/refs/branches/master`, { json: master }],
        [
          'POST',
          `${PR}/merge`,
          () => {
            merged = true
            return { json: pull({ state: 'MERGED' }) }
          },
        ],
      ])
      const seen = yield* host.change(ace, 552)
      // Git's forty characters name the same head as Bitbucket's twelve.
      const done = yield* host.merge(ace, { ...seen, headSha: '7f9d4e6279c8a1b2c3d4e5f60718293a4b5c6d7e' })
      assert.strictEqual(done.state, 'merged')
      // The way the repository chose, not Althar's first.
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, { merge_strategy: 'merge_commit' })
      const unchosen = cloud([
        ['GET', PR, { json: pull({ draft: false }) }],
        ['GET', `${ACE}/refs/branches/master`, { json: { ...master, default_merge_strategy: null } }],
        ['POST', `${PR}/merge`, { json: pull({ state: 'MERGED' }) }],
      ])
      yield* unchosen.host.merge(ace, { ...seen, headSha: null })
      assert.deepStrictEqual(unchosen.sent.find((request) => request.method === 'POST')?.body, { merge_strategy: 'squash' })
    }),
  )

  it.effect('merges in the way asked, reads a branch’s head and whether a pull request has it; no auto-merge, and no queue set', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', PR, { json: pull({ draft: false }) }],
        ['GET', `${ACE}/refs/branches/master`, { json: { ...master, target: { hash: '1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b' } } }],
        ['POST', `${PR}/merge`, { json: pull({ state: 'MERGED' }) }],
        [
          'GET',
          `${ACE}/merge-base/7f9d4e6279c8..1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b`,
          { json: { hash: '1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b' } },
        ],
        ['GET', `${ACE}/merge-base/7f9d4e6279c8..newer`, { json: { hash: '0000aaaa' } }],
      ])
      const seen = yield* host.change(ace, 552)
      yield* host.merge(ace, { ...seen, headSha: null }, { method: 'squash' })
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, { merge_strategy: 'squash' })
      assert.strictEqual(yield* host.branchHead(ace, 'master'), '1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b')
      assert.isTrue(yield* host.contains(ace, seen, '1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b'))
      assert.isFalse(yield* host.contains(ace, seen, 'newer'))
      assert.deepStrictEqual(yield* host.mergeWays(ace, 'master'), { queue: null, autoMerge: false, server: null })
      assert.strictEqual((yield* Effect.flip(host.merge(ace, seen, { auto: true }))).reason, 'rejected')
      assert.match((yield* Effect.flip(host.enqueue(ace, seen))).message, /no merge queue/)
      // In no queue, it is left as it is.
      assert.isFalse((yield* host.leaveQueue(ace, seen)).queued ?? true)
      assert.isFalse(sent.some((request) => request.method === 'DELETE'))
    }),
  )

  it.effect('says who made a commit: the account Bitbucket links its author to, an app’s user a bot, else as git names them', () =>
    Effect.gen(function* () {
      const { host } = cloud([
        ['GET', `${ACE}/commit/fixed`, { json: { author: { raw: 'Rovo Dev <rovo@bitbucket.test>', user: rovo } } }],
        ['GET', `${ACE}/commit/mine`, { json: { author: { raw: 'Mitch <mitch@x>', user: mitch } } }],
        ['GET', `${ACE}/commit/unlinked`, { json: { author: { raw: 'fixer[bot] <fixer@x>' } } }],
        ['GET', `${ACE}/commit/stranger`, { json: { author: { raw: 'Dana <dana@x>', user: null } } }],
      ])
      assert.deepInclude(yield* host.madeBy(ace, 'fixed'), { login: 'Rovo Dev', bot: true })
      assert.deepInclude(yield* host.madeBy(ace, 'mine'), { login: 'Mitch McCue', bot: false })
      assert.deepStrictEqual(yield* host.madeBy(ace, 'unlinked'), { id: 'fixer@x', login: 'fixer[bot]', name: 'fixer[bot]', bot: true })
      assert.deepStrictEqual(yield* host.madeBy(ace, 'stranger'), { id: 'dana@x', login: 'Dana', name: 'Dana', bot: false })
    }),
  )

  it.effect('reads the merge queue on a branch and whether a pull request is in it, puts it in by its merge, and takes it out', () =>
    Effect.gen(function* () {
      let queued = false
      const QUEUES = `${ACE}/merge-queues`
      const { host, sent } = cloud([
        ['GET', PR, { json: pull({ draft: false }) }],
        [
          'GET',
          `${QUEUES}?target_branch=master`,
          {
            json: {
              values: [
                { uuid: '{old}', name: 'Old', state: 'INACTIVE' },
                { uuid: '{q1}', name: 'Main', state: 'ACTIVE' },
              ],
            },
          },
        ],
        [
          'GET',
          `${QUEUES}?target_branch=develop`,
          {
            json: {
              values: [
                { uuid: '{q2}', name: 'Dev', state: 'DRAINING' },
                { uuid: '{q3}', name: 'Dev', state: 'SUSPENDED' },
              ],
            },
          },
        ],
        ['GET', `${QUEUES}?target_branch=hold`, { json: { values: [{ uuid: '{q4}', name: 'Hold', state: 'PAUSED' }] } }],
        ['GET', `${QUEUES}?target_branch=release`, { status: 403, json: { type: 'error', error: { message: 'Forbidden' } } }],
        ['GET', `${ACE}/refs/branches/master`, { json: { name: 'master' } }],
        [
          'POST',
          `${PR}/merge`,
          () => {
            queued = true
            return { status: 202, json: { task_id: 't1' } }
          },
        ],
        ['GET', `${QUEUES}/%7Bq1%7D/queue/552`, () => (queued ? { json: { status: 'QUEUED', rank: 1 } } : { status: 404, json: {} })],
        [
          'DELETE',
          `${QUEUES}/%7Bq1%7D/queue/552`,
          () => {
            queued = false
            return { status: 202 }
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.mergeWays(ace, 'master'), { queue: 'merge_queue', autoMerge: false, server: null })
      // A draining or suspended queue takes none, nor does a workspace that won't say; a paused one takes them and holds landing.
      assert.strictEqual((yield* host.mergeWays(ace, 'develop')).queue, null)
      assert.strictEqual((yield* host.mergeWays(ace, 'hold')).queue, 'merge_queue')
      assert.strictEqual((yield* host.mergeWays(ace, 'release')).queue, null)
      const seen = yield* host.change(ace, 552, { queue: true })
      assert.isFalse(seen.queued)
      assert.isUndefined((yield* host.change(ace, 552)).queued)
      // At a head it hasn't seen, nothing is sent.
      assert.deepInclude(yield* Effect.flip(host.enqueue(ace, { ...seen, headSha: 'a-head-nobody-saw' })), { status: 409 })
      assert.isFalse(sent.some((request) => request.method === 'POST'))
      assert.deepInclude(yield* host.enqueue(ace, seen), { state: 'open', queued: true })
      assert.strictEqual(sent.filter((request) => request.method === 'POST').length, 1)
      assert.isFalse((yield* host.leaveQueue(ace, seen)).queued)
      assert.strictEqual(sent.filter((request) => request.method === 'DELETE').length, 1)
      assert.isFalse((yield* host.change(ace, 552, { queue: true })).queued)
      // Out already, nothing more is asked.
      yield* host.leaveQueue(ace, seen)
      assert.strictEqual(sent.filter((request) => request.method === 'DELETE').length, 1)
    }),
  )

  it.effect('won’t merge a head it hasn’t seen, and says why Bitbucket won’t', () =>
    Effect.gen(function* () {
      const moved = cloud([['GET', PR, { json: pull({ source: { branch: { name: 'x' }, commit: { hash: '0123456789ab' } } }) }]])
      const seen = { ...(yield* moved.host.change(ace, 552)), headSha: '7f9d4e6279c8' }
      const error = yield* Effect.flip(moved.host.merge(ace, seen))
      // The runtime reads a 409 as "changed since you looked", as it does GitHub's.
      assert.deepInclude(error, { reason: 'rejected', status: 409 })
      assert.isFalse(moved.sent.some((request) => request.method === 'POST'))
      const refusing = cloud([
        ['GET', PR, { json: pull() }],
        ['GET', `${ACE}/refs/branches/master`, { json: { name: 'master' } }],
        [
          'POST',
          `${PR}/merge`,
          { status: 400, json: { type: 'error', error: { message: 'You can’t merge until you resolve all merge checks.' } } },
        ],
      ])
      const refused = yield* Effect.flip(refusing.host.merge(ace, { ...seen, headSha: null }))
      assert.deepInclude(refused, { reason: 'rejected', message: 'You can’t merge until you resolve all merge checks.' })
      assert.deepStrictEqual(refusing.sent.find((request) => request.method === 'POST')?.body, {})
    }),
  )

  it.effect('says a merge was never sent where what it reads first failed, and nothing of one whose own answer didn’t come', () =>
    Effect.gen(function* () {
      const down = { status: 503, json: {} }
      const seen = { ...(yield* cloud([['GET', PR, { json: pull() }]]).host.change(ace, 552)), headSha: null }
      const unread = cloud([['GET', PR, down]])
      assert.deepInclude(yield* Effect.flip(unread.host.merge(ace, seen)), { reason: 'unreachable', undone: true })
      const lost = cloud([
        ['GET', PR, { json: pull() }],
        ['GET', `${ACE}/refs/branches/master`, { json: { name: 'master' } }],
        ['POST', `${PR}/merge`, down],
      ])
      const error = yield* Effect.flip(lost.host.merge(ace, seen))
      assert.deepStrictEqual([error.reason, error.undone], ['unreachable', undefined])
    }),
  )

  it('reads a commit status’s state', () => {
    assert.strictEqual(statusState('SUCCESSFUL'), 'passed')
    assert.strictEqual(statusState('FAILED'), 'failed')
    assert.strictEqual(statusState('INPROGRESS'), 'running')
    assert.strictEqual(statusState('STOPPED'), 'cancelled')
    assert.strictEqual(statusState('SOMETHING_NEW'), 'neutral')
  })

  it('keeps Bitbucket’s times as the model does', () => {
    assert.strictEqual(iso('2023-11-20T17:45:17.742314+00:00'), '2023-11-20T17:45:17.742Z')
    assert.strictEqual(iso('2026-10-07T04:48:34+01:00'), '2026-10-07T03:48:34.000Z')
  })

  it.effect('reads checks from the head’s statuses, and knows a Pipelines run by its link', () =>
    Effect.gen(function* () {
      const status = (overrides: Record<string, unknown>) => ({
        type: 'build',
        refname: 'renovate/nock-15.x',
        created_on: '2026-10-07T04:48:50.371216+00:00',
        updated_on: '2026-10-07T04:49:30.770286+00:00',
        ...overrides,
      })
      const { host, sent } = cloud([
        [
          'GET',
          `${ACE}/commit/bc4323d6cdc1/statuses?pagelen=100`,
          {
            json: {
              values: [
                status({
                  key: 'renovate/stability-days',
                  state: 'SUCCESSFUL',
                  name: 'renovate/stability-days',
                  url: 'https://docs.renovatebot.com/key-concepts/minimum-release-age/',
                  description: 'Updates have met minimum release age requirement',
                  refname: null,
                }),
                status({
                  key: 'default',
                  state: 'FAILED',
                  name: 'Pipeline - default',
                  url: 'https://bitbucket.org/atlassian/atlassian-connect-express/pipelines/results/3025',
                  description: '',
                }),
                // Before Pipelines moved, its links went through the add-on.
                status({
                  key: '-142338526',
                  state: 'INPROGRESS',
                  name: 'Pipeline #188 for feature/BCAT-5931',
                  url: 'https://bitbucket.org/atlassian/atlassian-connect-express/addon/pipelines/home#!/results/188',
                }),
                // Another repository's run has its logs there.
                status({ key: 'fork', state: 'STOPPED', url: 'https://bitbucket.org/someone/fork/pipelines/results/7' }),
                status({ key: 'jenkins', state: 'SUCCESSFUL', url: null }),
              ],
              pagelen: 100,
              size: 5,
              page: 1,
            },
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.checks(ace, 'bc4323d6cdc1'), [
        {
          id: 'status:renovate/stability-days',
          name: 'renovate/stability-days',
          state: 'passed',
          url: 'https://docs.renovatebot.com/key-concepts/minimum-release-age/',
          summary: 'Updates have met minimum release age requirement',
        },
        {
          id: 'pipeline:3025',
          name: 'Pipeline - default',
          state: 'failed',
          url: 'https://bitbucket.org/atlassian/atlassian-connect-express/pipelines/results/3025',
          summary: null,
        },
        {
          id: 'pipeline:188',
          name: 'Pipeline #188 for feature/BCAT-5931',
          state: 'running',
          url: 'https://bitbucket.org/atlassian/atlassian-connect-express/addon/pipelines/home#!/results/188',
          summary: null,
        },
        {
          id: 'status:fork',
          name: 'fork',
          state: 'cancelled',
          url: 'https://bitbucket.org/someone/fork/pipelines/results/7',
          summary: null,
        },
        { id: 'status:jenkins', name: 'jenkins', state: 'passed', url: null, summary: null },
      ])
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('reads the end of a failed Pipelines step’s log from its storage, says why where it can’t, and nothing for other checks', () =>
    Effect.gen(function* () {
      const long = Array.from({ length: 300 }, (_, n) => `line ${n}`).join('\n')
      const step = (uuid: string, result: string | null) => ({
        type: 'pipeline_step',
        uuid,
        name: null,
        state: { name: 'COMPLETED', type: 'pipeline_step_state_completed', result: result === null ? null : { name: result } },
      })
      const run = `${ACE}/pipelines`
      const { host, sent } = cloud([
        ['GET', `${run}/3025/steps?pagelen=100`, { json: { values: [step('{a}', 'SUCCESSFUL'), step('{b}', 'FAILED')], pagelen: 2 } }],
        // As Bitbucket answers a finished step's log: a redirect to storage, signed in its URL, which refuses a token beside it.
        [
          'GET',
          `${run}/3025/steps/%7Bb%7D/log`,
          { status: 307, headers: { location: 'https://logs.s3.amazonaws.com/b?X-Amz-Signature=x' } },
        ],
        [
          'GET',
          'https://logs.s3.amazonaws.com/b?X-Amz-Signature=x',
          (request) =>
            request.headers.authorization === undefined
              ? { text: long }
              : { status: 400, text: '<Error><Code>InvalidArgument</Code><Message>Only one auth mechanism allowed</Message></Error>' },
        ],
        ['GET', `${run}/3024/steps?pagelen=100`, { json: { values: [step('{c}', 'SUCCESSFUL'), { uuid: '{d}', state: null }] } }],
        ['GET', `${run}/3023/steps?pagelen=100`, { json: { values: [step('{e}', 'ERROR')] } }],
        [
          'GET',
          `${run}/3023/steps/%7Be%7D/log`,
          { status: 404, json: { error: { message: 'Not Found', detail: 'Log in step {e} does not exist.' } } },
        ],
        ['GET', `${run}/3022/steps?pagelen=100`, { status: 500, text: 'down' }],
      ])
      const check = { name: 'Pipeline - default', state: 'failed' as const, url: null, summary: null }
      const log = yield* host.checkLog(ace, { ...check, id: 'pipeline:3025' })
      assert.strictEqual(log?.split('\n').length, 150)
      assert.isTrue(log?.endsWith('line 299'))
      assert.strictEqual(sent[1]?.headers.accept, '*/*')
      assert.isUndefined(sent[2]?.headers.authorization)
      assert.isNull(yield* host.checkLog(ace, { ...check, id: 'pipeline:3024' }))
      const gone = yield* Effect.flip(host.checkLog(ace, { ...check, id: 'pipeline:3023' }))
      assert.strictEqual(gone.reason, 'not_found')
      assert.strictEqual(gone.message, 'Not Found: Log in step {e} does not exist.')
      assert.isNull(yield* host.checkLog(ace, { ...check, id: 'status:jenkins' }))
      assert.strictEqual((yield* Effect.flip(host.checkLog(ace, { ...check, id: 'pipeline:3022' }))).reason, 'unreachable')
    }),
  )

  const comment = (id: number, user: object, updated: string, overrides: Record<string, unknown> = {}) => ({
    type: 'pullrequest_comment',
    id,
    content: { raw: `Comment ${id}`, markup: 'markdown' },
    user,
    created_on: updated,
    updated_on: updated,
    deleted: false,
    pending: false,
    links: { html: { href: `https://bitbucket.org/atlassian/atlassian-connect-express/pull-requests/552/_/diff#comment-${id}` } },
    ...overrides,
  })
  const inline = { from: null, to: 364, path: 'lib/store/sequelize.js', start_from: null, start_to: null }
  const comments = [
    comment(672805515, rovo, '2025-08-21T07:30:06.270878+00:00'),
    comment(672854442, mitch, '2025-08-21T09:08:55.320008+00:00', { inline, parent: null }),
    comment(672856085, vincent, '2025-08-21T09:27:42.939185+00:00', { inline, parent: { id: 672854442 } }),
    comment(672862654, vincent, '2025-08-21T09:26:28.539650+00:00', {
      inline: { ...inline, to: null, from: 360 },
      parent: { id: 672856085 },
    }),
    // A reply to one Bitbucket no longer lists starts a thread of its own, which a reply can still join.
    comment(672870474, vincent, '2025-08-21T09:40:24.782151+00:00', { parent: { id: 1 }, content: { raw: null } }),
    comment(672870475, vincent, '2025-08-21T09:41:00.000000+00:00', { deleted: true }),
    comment(672870476, mitch, '2025-08-21T09:42:00.000000+00:00', { pending: true }),
    comment(672870477, { display_name: 'Former user' }, '2025-08-21T09:43:00.000000+00:00', { user: undefined, links: undefined }),
  ]
  const activity = (entries: ReadonlyArray<object>, next?: string) => ({
    values: entries,
    pagelen: 50,
    ...(next === undefined ? {} : { next }),
  })
  const approval = (user: object, date: string) => ({ approval: { date, user, pullrequest: { type: 'pullrequest', id: 552 } } })
  const changes = (user: object, date: string) => ({ changes_requested: { date, user, pullrequest: { type: 'pullrequest', id: 552 } } })
  const member = (user: { readonly uuid: string }, yes: boolean): Route => [
    'GET',
    `${CLOUD}/workspaces/atlassian/members/${encodeURIComponent(user.uuid)}`,
    yes ? { json: { type: 'workspace_membership', user } } : { status: 404, json: { type: 'error', error: { message: 'Not a member' } } },
  ]

  it.effect('finds each reply’s thread even should an answer loop', () =>
    Effect.gen(function* () {
      const { host } = cloud([
        [
          'GET',
          `${PR}/comments?pagelen=100`,
          {
            json: {
              values: [
                comment(1, mitch, '2025-08-21T09:08:55.320008+00:00', { parent: { id: 2 } }),
                comment(2, mitch, '2025-08-21T09:09:55.320008+00:00', { parent: { id: 1 } }),
              ],
              pagelen: 100,
            },
          },
        ],
        ['GET', `${PR}/activity?pagelen=50`, { json: activity([]) }],
        member(mitch, true),
      ])
      const said = yield* host.activity(ace, 552, null)
      assert.deepStrictEqual(
        said.comments.map((one) => one.id),
        ['1', '2'],
      )
    }),
  )

  it.effect('reads what was said since a cursor, each reply in its thread, and who of the workspace said it', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        [
          'GET',
          `${PR}/comments?pagelen=100`,
          { json: { values: comments.slice(0, 4), next: `${PR}/comments?pagelen=100&page=2`, pagelen: 100 } },
        ],
        ['GET', `${PR}/comments?pagelen=100&page=2`, { json: { values: comments.slice(4), pagelen: 100 } }],
        [
          'GET',
          `${PR}/activity?pagelen=50`,
          {
            json: activity(
              [
                { update: { date: '2025-08-22T07:42:42.339018+00:00', state: 'OPEN' } },
                changes(mitch, '2025-08-21T10:00:00.000000+00:00'),
                approval(vincent, '2025-08-21T09:50:00.000000+00:00'),
                { comment: { id: 672854442, created_on: '2025-08-21T09:08:23.253704+00:00' } },
              ],
              `${PR}/activity?pagelen=50&ctx=older`,
            ),
          },
        ],
        [
          'GET',
          `${PR}/activity?pagelen=50&ctx=older`,
          {
            json: activity(
              [{ update: { date: '2025-08-21T07:23:15.940561+00:00', state: 'OPEN' } }],
              `${PR}/activity?pagelen=50&ctx=oldest`,
            ),
          },
        ],
        member(mitch, true),
        member(vincent, false),
      ])
      const said = yield* host.activity(ace, 552, '2025-08-21T09:00:00.000Z')
      assert.deepStrictEqual(
        said.comments.map((one) => [one.id, one.author.login, one.member, one.threadId, one.path, one.line, one.body]),
        [
          ['672854442', 'Mitch McCue', true, '672854442', 'lib/store/sequelize.js', 364, 'Comment 672854442'],
          ['672862654', 'Vincent Nguyen', false, '672854442', 'lib/store/sequelize.js', 360, 'Comment 672862654'],
          ['672856085', 'Vincent Nguyen', false, '672854442', 'lib/store/sequelize.js', 364, 'Comment 672856085'],
          ['672870474', 'Vincent Nguyen', false, '672870474', null, null, ''],
          ['672870477', 'ghost', false, '672870477', null, null, 'Comment 672870477'],
        ],
      )
      assert.strictEqual(
        said.comments[0]?.url,
        'https://bitbucket.org/atlassian/atlassian-connect-express/pull-requests/552/_/diff#comment-672854442',
      )
      assert.isNull(said.comments[4]?.url)
      assert.deepStrictEqual(
        said.reviews.map((review) => [review.verdict, review.author.login, review.member, review.at]),
        [
          ['approved', 'Vincent Nguyen', false, '2025-08-21T09:50:00.000Z'],
          ['changes_requested', 'Mitch McCue', true, '2025-08-21T10:00:00.000Z'],
        ],
      )
      assert.strictEqual(said.reviews[0]?.url, 'https://bitbucket.org/atlassian/atlassian-connect-express/pull-requests/552')
      assert.strictEqual(said.cursor, '2025-08-21T10:00:00.000Z')
      // The activity is newest first: a page that ends before the cursor is the last one asked for.
      assert.isTrue(sent.some((request) => request.url.includes('ctx=older')))
      assert.isFalse(sent.some((request) => request.url.includes('ctx=oldest')))
      // Each author asked about once.
      assert.lengthOf(
        sent.filter((request) => request.url.includes('/members/')),
        2,
      )
    }),
  )

  it.effect('reads everything from the start without a cursor, a bot’s comments included', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', `${PR}/comments?pagelen=100`, { json: { values: comments.slice(0, 1) } }],
        [
          'GET',
          `${PR}/activity?pagelen=50`,
          { json: activity([approval(mitch, '2025-08-21T07:00:00.000000+00:00')], `${PR}/activity?p=2`) },
        ],
        ['GET', `${PR}/activity?p=2`, { json: activity([changes({ display_name: 'Former user' }, '2025-08-21T06:00:00.000000+00:00')]) }],
        member(rovo, false),
        member(mitch, true),
      ])
      const said = yield* host.activity(ace, 552, null)
      assert.deepStrictEqual(
        said.comments.map((one) => [one.author.login, one.author.bot, one.threadId]),
        [['Rovo Dev', true, '672805515']],
      )
      assert.deepStrictEqual(
        said.reviews.map((review) => [review.verdict, review.author.login, review.member]),
        [
          ['changes_requested', 'Former user', false],
          ['approved', 'Mitch McCue', true],
        ],
      )
      assert.strictEqual(said.cursor, '2025-08-21T07:30:06.270Z')
      assert.isTrue(sent.some((request) => request.url.endsWith('p=2')))
      const quiet = cloud([
        ['GET', `${PR}/comments?pagelen=100`, { json: { values: [] } }],
        ['GET', `${PR}/activity?pagelen=50`, { json: activity([]) }],
      ])
      assert.deepStrictEqual(yield* quiet.host.activity(ace, 552, '2025-08-21T09:00:00.000Z'), {
        comments: [],
        reviews: [],
        cursor: '2025-08-21T09:00:00.000Z',
      })
    }),
  )

  it.effect('follows a next page only on Bitbucket’s API, where the credential may go', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        [
          'GET',
          `${PR}/comments?pagelen=100`,
          { json: { values: comments.slice(0, 1), next: 'https://bitbucket.example.com/2.0/comments?page=2' } },
        ],
        [
          'GET',
          `${PR}/activity?pagelen=50`,
          { json: activity([approval(mitch, '2025-08-21T07:00:00.000000+00:00')], `${CLOUD}.example.com/activity?page=2`) },
        ],
        member(rovo, false),
        member(mitch, true),
      ])
      const said = yield* host.activity(ace, 552, null)
      assert.lengthOf(said.comments, 1)
      assert.lengthOf(said.reviews, 1)
      // Neither next page is asked: each is off the API, one on another host, one beside the API's own path.
      assert.isTrue(sent.every((request) => request.url.startsWith(`${CLOUD}/`)))
    }),
  )

  it.effect('counts everyone an outsider when the workspace’s members can’t be read, says so once, and goes on listening', () =>
    Effect.gen(function* () {
      const logged: Array<{ readonly level: string; readonly message: unknown }> = []
      const logger = Logger.make(({ logLevel, message }) => logged.push({ level: logLevel, message }))
      const scopes = {
        status: 403,
        json: {
          type: 'error',
          error: {
            message: 'Your credentials lack one or more required privilege scopes.',
            detail: { granted: [], required: ['workspace'] },
          },
        },
      }
      const { host, sent } = cloud([
        ['GET', `${PR}/comments?pagelen=100`, { json: { values: comments.slice(1, 3) } }],
        ['GET', `${PR}/activity?pagelen=50`, { json: activity([]) }],
        ['GET', /\/members\//, scopes],
      ])
      const first = yield* host.activity(ace, 552, null).pipe(Effect.provide(Logger.layer([logger])))
      assert.deepStrictEqual(
        first.comments.map((one) => [one.author.login, one.member]),
        [
          ['Mitch McCue', false],
          ['Vincent Nguyen', false],
        ],
      )
      const again = yield* host.activity(ace, 552, null).pipe(Effect.provide(Logger.layer([logger])))
      assert.lengthOf(again.comments, 2)
      assert.lengthOf(
        sent.filter((request) => request.url.includes('/members/')),
        4,
      )
      const warnings = logged.filter((entry) => entry.level === 'Warn')
      assert.lengthOf(warnings, 1)
      assert.include(String(warnings[0]?.message), 'Your credentials lack one or more required privilege scopes.')
    }),
  )

  it.effect('replies in a thread, or in the conversation', () =>
    Effect.gen(function* () {
      const answer = comment(672900000, vincent, '2025-08-22T08:00:00.000000+00:00')
      const { host, sent } = cloud([['POST', `${PR}/comments`, { status: 201, json: answer }]])
      const threaded = yield* host.reply(ace, 552, { body: 'Done', threadId: '672854442' })
      assert.deepInclude(threaded, { threadId: '672854442', member: true })
      assert.deepStrictEqual(sent[0]?.body, { content: { raw: 'Done' }, parent: { id: 672854442 } })
      const loose = yield* host.reply(ace, 552, { body: 'Done', threadId: null })
      assert.strictEqual(loose.threadId, '672900000')
      assert.deepStrictEqual(sent[1]?.body, { content: { raw: 'Done' } })
    }),
  )

  it.effect('pushes over HTTPS with the token, as Bitbucket’s own user for it', () =>
    Effect.gen(function* () {
      const target = yield* cloud([]).host.pushTarget(ace)
      assert.strictEqual(target.url, 'https://bitbucket.org/atlassian/atlassian-connect-express.git')
      assert.strictEqual(target.header, `Authorization: Basic ${Buffer.from('x-bitbucket-api-token-auth:ATATT3x').toString('base64')}`)
      const access = yield* cloud([], 'bearer').host.pushTarget(ace)
      assert.strictEqual(access.header, `Authorization: Basic ${Buffer.from('x-token-auth:ATCTT3x').toString('base64')}`)
    }),
  )
})

const SERVER = 'https://git.meridian.dev'
const DC = `${SERVER}/rest/api/latest`
const MY = `${DC}/projects/PRJ/repos/my-repo`
const PULL = `${MY}/pull-requests/101`

const prj: Repository = {
  id: '1',
  path: ['PRJ', 'my-repo'],
  defaultBranch: 'master',
  webUrl: `${SERVER}/projects/PRJ/repos/my-repo`,
  canPush: true,
  // The repository's own choice, a merge commit, first.
  merges: ['merge', 'squash'],
  parent: null,
}

const center = (routes: ReadonlyArray<Route>) => {
  const { fetch, sent } = stubFetch(routes)
  return {
    host: dc.makeBitbucketDataCenter({
      fetch,
      apiUrl: `${DC}/`,
      webUrl: `${SERVER}/`,
      credential: Effect.succeed({ kind: 'bearer', token: 'BBDC-t' }),
    }),
    sent,
  }
}

const jane = {
  name: 'jcitizen',
  emailAddress: 'jane@example.com',
  id: 101,
  displayName: 'Jane Citizen',
  active: true,
  slug: 'jcitizen',
  type: 'NORMAL',
}
const tom = { name: 'tom', emailAddress: 'tom@example.com', id: 115026, displayName: 'Tom', active: true, slug: 'tom', type: 'NORMAL' }
const bot = { name: 'bot-prj-1', id: 7, displayName: 'Project token', active: true, slug: 'bot-prj-1', type: 'SERVICE' }

const page = (values: ReadonlyArray<unknown>, nextPageStart?: number) => ({
  size: values.length,
  limit: 100,
  isLastPage: nextPageStart === undefined,
  values,
  start: 0,
  ...(nextPageStart === undefined ? {} : { nextPageStart }),
})

const ref = (branch: string, commit: string, project = 'PRJ') => ({
  id: `refs/heads/${branch}`,
  displayId: branch,
  latestCommit: commit,
  type: 'BRANCH',
  repository: { slug: 'my-repo', id: 1, name: 'My repo', project: { key: project, id: 1, name: 'My Cool Project' } },
})

const pr = (overrides: Record<string, unknown> = {}) => ({
  id: 101,
  version: 3,
  title: 'Talking Nerdy',
  description: 'It’s a kludge, but put the tuple from the database in the cache.',
  state: 'OPEN',
  open: true,
  closed: false,
  draft: true,
  createdDate: 1359075920000,
  updatedDate: 1359085920000,
  fromRef: ref('feature-ABC-123', 'babecafebabecafebabecafebabecafebabecafe'),
  toRef: ref('master', 'deadbeefdeadbeefdeadbeefdeadbeefdeadbeef'),
  locked: false,
  author: { user: tom, role: 'AUTHOR', approved: false, status: 'UNAPPROVED' },
  reviewers: [
    { user: jane, lastReviewedCommit: '7549846524f8aed2bd1c0249993ae1bf9d3c9998', role: 'REVIEWER', approved: true, status: 'APPROVED' },
  ],
  participants: [],
  links: { self: [{ href: `${SERVER}/projects/PRJ/repos/my-repo/pull-requests/101` }] },
  ...overrides,
})

/** Data Center says who is signed in only in a header. */
const whoami = (name: string | null, id?: string): Route => [
  'GET',
  `${DC}/application-properties`,
  {
    json: { version: '9.4.2', buildNumber: '9004002', buildDate: '1718694830000', displayName: 'Bitbucket' },
    headers: { ...(name === null ? {} : { 'x-ausername': name }), ...(id === undefined ? {} : { 'x-auserid': id }) },
  },
]

describe('Bitbucket Data Center as a code host', () => {
  it.effect('reads the landed commit from the merged PR, separately from its source head', () =>
    Effect.gen(function* () {
      const { host } = center([['GET', PULL, { json: pr({ state: 'MERGED', properties: { mergeCommit: { id: 'landed' } } }) }]])
      const seen = yield* host.change(prj, 101)
      assert.strictEqual(seen.mergeCommit, 'landed')
      assert.strictEqual(seen.headSha, 'babecafebabecafebabecafebabecafebabecafe')
    }),
  )

  it.effect('says who it is signed in as, from the header it answers with', () =>
    Effect.gen(function* () {
      const { host, sent } = center([whoami('jcitizen', '101'), ['GET', `${DC}/users?filter=jcitizen&limit=100`, { json: page([jane]) }]])
      assert.deepStrictEqual(yield* host.account, { id: '101', login: 'jcitizen', name: 'Jane Citizen' })
      assert.strictEqual(sent[0]?.headers.authorization, 'Bearer BBDC-t')
      assert.deepStrictEqual(host.capabilities, {
        drafts: true,
        checkLogs: false,
        threads: true,
        reviews: true,
        pictures: false,
        reopen: true,
        rerun: false,
      })
      // A project's token signs in as a service account, which the users aren't listed with.
      const project = center([whoami('bot-prj-1', '7'), ['GET', /\/users\?filter=/, { json: page([]) }]])
      assert.deepStrictEqual(yield* project.host.account, { id: '7', login: 'bot-prj-1', name: null })
      const unlisted = center([whoami('bot-prj-1'), ['GET', /\/users\?filter=/, { status: 401, json: { errors: [{ message: 'No' }] } }]])
      assert.deepStrictEqual(yield* unlisted.host.account, { id: 'bot-prj-1', login: 'bot-prj-1', name: null })
      // Signed in as no one, the token is no good.
      assert.strictEqual((yield* Effect.flip(center([whoami(null)]).host.account)).reason, 'unauthorized')
    }),
  )

  it.effect('reads Data Center review metadata, membership and the target commit', () =>
    Effect.gen(function* () {
      const { host } = center([
        ['GET', `${DC}/projects/PRJ/repos/my-repo/pull-requests/101`, { json: pr() }],
        [
          'GET',
          `${DC}/users?filter=tom&permission=REPO_WRITE&permission.projectKey=PRJ&permission.repositorySlug=my-repo&limit=100`,
          { json: page([tom]) },
        ],
      ])
      assert.isTrue(host.capabilities.reviews)
      assert.deepInclude(yield* host.changeToReview(prj, 101), {
        member: true,
        fork: null,
        baseSha: 'deadbeefdeadbeefdeadbeefdeadbeefdeadbeef',
      })
    }),
  )

  it.effect('tells an account that may not do something from a token that no longer works, though both are 401', () =>
    Effect.gen(function* () {
      const denied = {
        status: 401,
        json: { errors: [{ context: null, message: 'You are not permitted to access this resource', exceptionName: null }] },
      }
      const signedIn = center([whoami('jcitizen'), ['GET', MY, denied]])
      assert.deepInclude(yield* Effect.flip(signedIn.host.repository(['PRJ', 'my-repo'])), {
        reason: 'forbidden',
        status: 401,
        message: 'You are not permitted to access this resource',
      })
      const expired = center([
        ['GET', `${DC}/application-properties`, { status: 401, json: { errors: [{ message: 'Authentication failed' }] } }],
        ['GET', MY, denied],
      ])
      assert.strictEqual((yield* Effect.flip(expired.host.repository(['PRJ', 'my-repo']))).reason, 'unauthorized')
    }),
  )

  it.effect('reads a repository from its remote: its default branch, whether the account may push, and how it merges', () =>
    Effect.gen(function* () {
      const repository = {
        slug: 'my-repo',
        id: 1,
        name: 'My repo',
        hierarchyId: 'e3c939f9ef4a7fae272e',
        scmId: 'git',
        state: 'AVAILABLE',
        forkable: true,
        project: { key: 'PRJ', id: 1, name: 'My Cool Project', public: false, type: 'NORMAL' },
        public: false,
        links: {
          clone: [{ href: `${SERVER}/scm/prj/my-repo.git`, name: 'http' }],
          self: [{ href: `${SERVER}/projects/PRJ/repos/my-repo/browse` }],
        },
      }
      const strategy = (id: string, enabled: boolean) => ({ id, enabled, flag: '', name: id })
      const { host, sent } = center([
        ['GET', `${DC}/projects/prj/repos/my-repo`, { json: repository }],
        ['GET', `${MY}/default-branch`, { json: { id: 'refs/heads/master', displayId: 'master', type: 'BRANCH' } }],
        ['GET', `${DC}/repos?projectkey=PRJ&name=My%20repo&permission=REPO_WRITE&limit=100`, { json: page([{ id: 2 }, { id: 1 }]) }],
        [
          'GET',
          `${MY}/settings/pull-requests`,
          {
            json: {
              mergeConfig: {
                defaultStrategy: strategy('no-ff', true),
                strategies: [strategy('no-ff', true), strategy('ff', true), strategy('squash', true), strategy('rebase-ff-only', false)],
                type: 'REPOSITORY',
              },
              requiredApprovers: 0,
            },
          },
        ],
        [
          'GET',
          `${DC}/projects/~DANA/repos/scratch`,
          // A personal fork of PRJ's repository.
          {
            json: {
              ...repository,
              slug: 'scratch',
              id: 9,
              project: { key: '~DANA' },
              links: {},
              origin: { ...repository, project: { key: 'PRJ' } },
            },
          },
        ],
        ['GET', `${DC}/projects/~DANA/repos/scratch/default-branch`, { json: { id: 'refs/heads/main', displayId: 'main' } }],
        ['GET', /\/repos\?projectkey=~DANA/, { json: page([]) }],
        ['GET', `${DC}/projects/~DANA/repos/scratch/settings/pull-requests`, { json: {} }],
      ])
      // An HTTPS remote's path, under the server's own path, with the project's key as git spells it.
      assert.deepStrictEqual(yield* host.repository(['bitbucket', 'scm', 'prj', 'my-repo']), prj)
      assert.strictEqual(sent[0]?.headers.authorization, 'Bearer BBDC-t')
      const own = yield* host.repository(['~DANA', 'scratch'])
      assert.deepStrictEqual(own, {
        id: '9',
        path: ['~DANA', 'scratch'],
        defaultBranch: 'main',
        webUrl: `${SERVER}/projects/~DANA/repos/scratch`,
        canPush: false,
        merges: [],
        // With the addresses Data Center gives to clone it by.
        parent: { path: ['PRJ', 'my-repo'], addresses: [`${SERVER}/scm/prj/my-repo.git`] },
      })
    }),
  )

  it('merges the way the repository chose, or else in Althar’s order of the ways it allows', () => {
    assert.deepStrictEqual(dc.mergesOf(['no-ff', 'ff', 'squash'], 'no-ff'), ['merge', 'squash'])
    assert.deepStrictEqual(dc.mergesOf(['no-ff', 'ff', 'squash']), ['squash', 'merge'])
    assert.deepStrictEqual(dc.mergesOf(['ff-only', 'rebase-no-ff'], 'squash'), ['merge', 'rebase'])
    assert.strictEqual(dc.strategyOf(['no-ff', 'squash'], 'no-ff'), 'no-ff')
    assert.strictEqual(dc.strategyOf(['no-ff', 'squash'], 'ff-only'), 'squash')
    assert.strictEqual(dc.strategyOf(['ff', 'no-ff']), 'no-ff')
    assert.strictEqual(dc.strategyOf(['squash-ff-only', 'squash']), 'squash')
    assert.strictEqual(dc.strategyOf(['ff-only', 'rebase-ff-only']), 'rebase-ff-only')
    assert.isUndefined(dc.strategyOf([]))
  })

  it.effect('finds the open pull request from a branch into this repository', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        [
          'GET',
          `${MY}/pull-requests?at=refs%2Fheads%2Ffeature-ABC-123&direction=OUTGOING&state=OPEN`,
          // From this branch into a fork's parent isn't this repository's.
          { json: page([pr({ id: 7, toRef: ref('master', 'deadbeef', 'UPSTREAM') }), pr()]) },
        ],
        ['GET', /pull-requests\?at=refs%2Fheads%2Fother/, { json: page([pr({ fromRef: ref('other-too', 'babecafe') })]) }],
      ])
      assert.deepStrictEqual(yield* host.findChange(prj, 'feature-ABC-123'), {
        id: '1:101',
        number: 101,
        title: 'Talking Nerdy',
        body: 'It’s a kludge, but put the tuple from the database in the cache.',
        url: `${SERVER}/projects/PRJ/repos/my-repo/pull-requests/101`,
        state: 'open',
        draft: true,
        source: 'feature-ABC-123',
        target: 'master',
        headSha: 'babecafebabecafebabecafebabecafebabecafe',
        author: { id: '115026', login: 'tom', name: 'Tom', bot: false },
        additions: null,
        deletions: null,
        changedFiles: null,
        updatedAt: '2013-01-25T03:52:00.000Z',
        headRepository: null,
      })
      assert.isNull(yield* host.findChange(prj, 'other'))
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('finds every pull request open from a branch into this repository, one into each branch it goes to', () =>
    Effect.gen(function* () {
      const { host } = center([
        [
          'GET',
          `${MY}/pull-requests?at=refs%2Fheads%2Ffeature-ABC-123&direction=OUTGOING&state=OPEN`,
          {
            json: page([
              pr({ id: 7, toRef: ref('master', 'deadbeef', 'UPSTREAM') }),
              pr(),
              pr({ id: 102, toRef: ref('release/0.8', 'deadbeef') }),
            ]),
          },
        ],
      ])
      assert.deepStrictEqual(
        (yield* host.findChanges(prj, 'feature-ABC-123')).map((change) => [change.number, change.target]),
        [
          [101, 'master'],
          [102, 'release/0.8'],
        ],
      )
    }),
  )

  it.effect('says the fork a pull request’s branch is on, by its project and slug', () =>
    Effect.gen(function* () {
      const { host } = center([['GET', `${MY}/pull-requests/101`, { json: pr({ fromRef: ref('feature-ABC-123', 'babecafe', 'DANA') }) }]])
      assert.deepStrictEqual((yield* host.change(prj, 101)).headRepository, ['DANA', 'my-repo'])
    }),
  )

  it.effect('opens a draft pull request, adopts one open from its branch, and says why Data Center refuses', () =>
    Effect.gen(function* () {
      let open = false
      const { host, sent } = center([
        ['GET', /pull-requests\?at=/, () => ({ json: page(open ? [pr()] : []) })],
        [
          'POST',
          `${MY}/pull-requests`,
          () => {
            open = true
            return { status: 201, json: pr() }
          },
        ],
      ])
      const change = { title: 'Talking Nerdy', body: 'Body', source: 'feature-ABC-123', target: 'master', draft: true }
      assert.strictEqual((yield* host.openChange(prj, change)).number, 101)
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, {
        title: 'Talking Nerdy',
        description: 'Body',
        fromRef: { id: 'refs/heads/feature-ABC-123', repository: { slug: 'my-repo', project: { key: 'PRJ' } } },
        toRef: { id: 'refs/heads/master', repository: { slug: 'my-repo', project: { key: 'PRJ' } } },
        draft: true,
      })
      assert.strictEqual((yield* host.openChange(prj, change)).number, 101)
      assert.lengthOf(
        sent.filter((request) => request.method === 'POST'),
        1,
      )
      let asked = 0
      const raced = center([
        ['GET', /pull-requests\?at=/, () => ({ json: page((asked += 1) === 1 ? [] : [pr()]) })],
        [
          'POST',
          `${MY}/pull-requests`,
          {
            status: 409,
            json: {
              errors: [
                {
                  context: null,
                  message: 'Only one pull request may be open for a given source and target branch',
                  exceptionName: 'com.atlassian.bitbucket.pull.DuplicatePullRequestException',
                },
              ],
            },
          },
        ],
      ])
      assert.strictEqual((yield* raced.host.openChange(prj, change)).number, 101)
      const refused = center([
        ['GET', /pull-requests\?at=/, { json: page([]) }],
        [
          'POST',
          `${MY}/pull-requests`,
          { status: 409, json: { errors: [{ message: 'The target branch is already up-to-date with the source branch.' }] } },
        ],
      ])
      assert.deepInclude(yield* Effect.flip(refused.host.openChange(prj, change)), {
        reason: 'rejected',
        message: 'The target branch is already up-to-date with the source branch.',
      })
    }),
  )

  it.effect('opens one from a fork’s branch into the repository it was forked from, and finds it from the fork', () =>
    Effect.gen(function* () {
      const fork: Repository = { ...prj, id: '2', path: ['~YOU', 'my-repo'] }
      const { host, sent } = center([
        ['GET', /\/projects\/~YOU\/repos\/my-repo\/pull-requests\?at=/, { json: page([]) }],
        ['POST', `${MY}/pull-requests`, { status: 201, json: pr() }],
      ])
      const change = { title: 't', body: '', source: 'feature-ABC-123', target: 'master', draft: false, from: fork }
      assert.strictEqual((yield* host.openChange(prj, change)).number, 101)
      assert.deepStrictEqual((sent[1]?.body as { fromRef: unknown } | undefined)?.fromRef, {
        id: 'refs/heads/feature-ABC-123',
        repository: { slug: 'my-repo', project: { key: '~YOU' } },
      })
    }),
  )

  it.effect('reads a pull request’s state: open, merged, declined', () =>
    Effect.gen(function* () {
      const { host } = center([
        ['GET', `${MY}/pull-requests/1`, { json: pr({ id: 1, state: 'MERGED', draft: undefined, author: null, links: undefined }) }],
        ['GET', `${MY}/pull-requests/2`, { json: pr({ id: 2, state: 'DECLINED', description: null }) }],
      ])
      const merged = yield* host.change(prj, 1)
      assert.deepInclude(merged, { state: 'merged', draft: false, author: null, url: `${prj.webUrl}/pull-requests/1` })
      assert.deepInclude(yield* host.change(prj, 2), { state: 'closed', body: '' })
    }),
  )

  it.effect('says when a pull request conflicts with its target, from the merge result Data Center keeps current', () =>
    Effect.gen(function* () {
      const result = (outcome: string, current?: boolean) => ({
        properties: { mergeResult: { outcome, ...(current === undefined ? {} : { current }) } },
      })
      const { host } = center([
        ['GET', `${MY}/pull-requests/1`, { json: pr({ id: 1, ...result('CONFLICTED', true) }) }],
        ['GET', `${MY}/pull-requests/2`, { json: pr({ id: 2, ...result('CLEAN', true) }) }],
        ['GET', `${MY}/pull-requests/3`, { json: pr({ id: 3, ...result('CONFLICTED', false) }) }],
        ['GET', `${MY}/pull-requests/4`, { json: pr({ id: 4, ...result('UNKNOWN') }) }],
        ['GET', PULL, { json: pr() }],
      ])
      assert.isTrue((yield* host.change(prj, 1)).conflicts)
      assert.isFalse((yield* host.change(prj, 2)).conflicts)
      // From before a branch moved, or not worked out: nothing is claimed.
      assert.notProperty(yield* host.change(prj, 3), 'conflicts')
      assert.notProperty(yield* host.change(prj, 4), 'conflicts')
      assert.notProperty(yield* host.change(prj, 101), 'conflicts')
    }),
  )

  it.effect('gives a pull request another title or description at the version it read, keeping the rest, and says why it can’t', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        ['GET', PULL, { json: pr() }],
        ['PUT', PULL, { json: pr({ title: 'Cache the tuple', version: 4 }) }],
      ])
      const edited = yield* host.editChange(prj, yield* host.change(prj, 101), { title: 'Cache the tuple' })
      assert.strictEqual(edited.title, 'Cache the tuple')
      // Everything it has goes back with it, its description and reviewers as they are, its draft too.
      assert.deepStrictEqual(sent.find((request) => request.method === 'PUT')?.body, {
        version: 3,
        title: 'Cache the tuple',
        description: 'It’s a kludge, but put the tuple from the database in the cache.',
        reviewers: [{ user: { name: 'jcitizen' } }],
        draft: true,
      })
      const described = center([
        ['GET', PULL, { json: pr({ draft: undefined, reviewers: undefined }) }],
        ['PUT', PULL, { json: pr({ description: 'Only this', version: 4 }) }],
      ])
      yield* described.host.editChange(prj, yield* host.change(prj, 101), { body: 'Only this' })
      assert.deepStrictEqual(described.sent.find((request) => request.method === 'PUT')?.body, {
        version: 3,
        title: 'Talking Nerdy',
        description: 'Only this',
        reviewers: [],
      })
      // A stacked change goes into another branch once the one below merges, in the repository it went into.
      const based = center([
        ['GET', PULL, { json: pr({ draft: undefined, reviewers: undefined }) }],
        ['PUT', PULL, { json: pr({ version: 4 }) }],
      ])
      yield* based.host.editChange(prj, yield* host.change(prj, 101), { base: 'main' })
      assert.deepInclude(based.sent.find((request) => request.method === 'PUT')?.body, {
        toRef: {
          id: 'refs/heads/main',
          repository: { slug: pr().toRef.repository.slug, project: { key: pr().toRef.repository.project.key } },
        },
      })
      // An account that may not edit it hears Data Center's words, as forbidden.
      const refusing = center([
        whoami('jcitizen'),
        ['GET', PULL, { json: pr() }],
        [
          'PUT',
          PULL,
          { status: 401, json: { errors: [{ message: 'You are not permitted to access this resource', exceptionName: null }] } },
        ],
      ])
      assert.deepInclude(yield* Effect.flip(refusing.host.editChange(prj, yield* host.change(prj, 101), { title: 'No' })), {
        reason: 'forbidden',
        message: 'You are not permitted to access this resource',
      })
    }),
  )

  it.effect('marks a draft ready at the version it read, keeping its reviewers', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        ['GET', PULL, { json: pr() }],
        ['PUT', PULL, { json: pr({ draft: false, version: 4 }) }],
      ])
      assert.isFalse((yield* host.markReady(prj, yield* host.change(prj, 101))).draft)
      assert.deepStrictEqual(sent.find((request) => request.method === 'PUT')?.body, {
        version: 3,
        title: 'Talking Nerdy',
        description: 'It’s a kludge, but put the tuple from the database in the cache.',
        reviewers: [{ user: { name: 'jcitizen' } }],
        draft: false,
      })
      const ready = center([['GET', PULL, { json: pr({ draft: false, description: undefined, reviewers: undefined }) }]])
      assert.isFalse((yield* ready.host.markReady(prj, yield* host.change(prj, 101))).draft)
      assert.isFalse(ready.sent.some((request) => request.method === 'PUT'))
    }),
  )

  const settings = (defaultStrategy?: object) => ({
    json: {
      mergeConfig: {
        ...(defaultStrategy === undefined ? {} : { defaultStrategy }),
        strategies: [
          { id: 'no-ff', enabled: true },
          { id: 'squash', enabled: true },
        ],
      },
    },
  })

  it.effect('declines a pull request at the version it read, and deletes its branch with the branch utilities', () =>
    Effect.gen(function* () {
      let state = 'OPEN'
      const { host, sent } = center([
        ['GET', PULL, () => ({ json: pr({ state }) })],
        [
          'POST',
          `${PULL}/decline?version=3`,
          () => {
            state = 'DECLINED'
            return { json: pr({ state, version: 4 }) }
          },
        ],
        ['DELETE', `${SERVER}/rest/branch-utils/latest/projects/PRJ/repos/my-repo/branches`, { status: 204 }],
      ])
      const seen = yield* host.change(prj, 101)
      const closed = yield* host.closeChange(prj, seen)
      assert.strictEqual(closed.state, 'closed')
      yield* host.deleteBranch(prj, closed)
      assert.deepStrictEqual(sent.find((one) => one.method === 'DELETE')?.body, { name: 'refs/heads/feature-ABC-123', dryRun: false })
      // Declined already, it is left as it is.
      assert.strictEqual(sent.filter((one) => one.method === 'POST').length, 1)
      yield* host.closeChange(prj, closed)
      assert.strictEqual(sent.filter((one) => one.method === 'POST').length, 1)
    }),
  )

  it.effect('turns auto-merge on from 8.15, in the way asked, reads it back, and turns it off', () =>
    Effect.gen(function* () {
      let on = false
      const { host, sent } = center([
        whoami('jcitizen'),
        ['GET', PULL, { json: pr({ draft: false }) }],
        ['GET', `${MY}/settings/pull-requests`, settings({ id: 'no-ff', enabled: true })],
        [
          'POST',
          `${PULL}/auto-merge`,
          () => {
            on = true
            return { json: { autoMergeEnabled: true } }
          },
        ],
        ['GET', `${PULL}/auto-merge`, () => (on ? { json: { autoMergeEnabled: true } } : { status: 404, json: { errors: [] } })],
        [
          'DELETE',
          `${PULL}/auto-merge`,
          () => {
            on = false
            return { status: 204 }
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.mergeWays(prj, 'master'), {
        queue: null,
        autoMerge: true,
        server: 'Bitbucket Data Center 9.4.2',
      })
      const seen = yield* host.change(prj, 101)
      assert.isFalse((yield* host.change(prj, 101, { queue: true })).autoMerge ?? true)
      assert.deepInclude(yield* host.merge(prj, seen, { auto: true, method: 'squash' }), { state: 'open', autoMerge: true })
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, { strategyId: 'squash' })
      assert.isTrue((yield* host.change(prj, 101, { queue: true })).autoMerge)
      assert.isFalse((yield* host.leaveQueue(prj, seen)).autoMerge)
      assert.isTrue(sent.some((request) => request.method === 'DELETE'))
      // An older server has none: said so, and nothing is asked of it.
      const older = center([
        ['GET', `${DC}/application-properties`, { json: { version: '8.9.4', buildNumber: '8009004', displayName: 'Bitbucket' } }],
        ['GET', PULL, { json: pr({ draft: false }) }],
        ['GET', `${MY}/settings/pull-requests`, settings()],
      ])
      assert.isFalse((yield* older.host.mergeWays(prj, 'master')).autoMerge)
      assert.strictEqual((yield* Effect.flip(older.host.merge(prj, seen, { auto: true }))).reason, 'rejected')
      assert.isFalse(older.sent.some((request) => request.url.endsWith('/auto-merge')))
    }),
  )

  it.effect('reads a branch’s head, and whether a pull request has a commit, by the commits between', () =>
    Effect.gen(function* () {
      const { host } = center([
        [
          'GET',
          `${MY}/branches?filterText=release%2F1.0&limit=100`,
          { json: page([ref('release/1.0-rc', 'cafe'), ref('release/1.0', 'beef')]) },
        ],
        ['GET', PULL, { json: pr({ draft: false }) }],
        ['GET', `${MY}/commits?since=babecafebabecafebabecafebabecafebabecafe&until=beef&limit=1`, { json: page([]) }],
        ['GET', `${MY}/commits?since=babecafebabecafebabecafebabecafebabecafe&until=newer&limit=1`, { json: page([{ id: 'newer' }]) }],
      ])
      assert.strictEqual(yield* host.branchHead(prj, 'release/1.0'), 'beef')
      const seen = yield* host.change(prj, 101)
      assert.isTrue(yield* host.contains(prj, seen, 'beef'))
      assert.isFalse(yield* host.contains(prj, seen, 'newer'))
      assert.strictEqual((yield* Effect.flip(host.branchHead(prj, 'gone'))).reason, 'not_found')
    }),
  )

  it.effect('says who made a commit: the user Data Center links its author to, a service account a bot, else as git names them', () =>
    Effect.gen(function* () {
      const { host } = center([
        [
          'GET',
          `${MY}/commits/fixed`,
          { json: { id: 'fixed', author: { name: 'ci-fixer', emailAddress: 'ci@x', id: 7, displayName: 'CI fixer', type: 'SERVICE' } } },
        ],
        ['GET', `${MY}/commits/mine`, { json: { id: 'mine', author: { name: 'jdoe', emailAddress: 'j@x', id: 3, type: 'NORMAL' } } }],
        ['GET', `${MY}/commits/stranger`, { json: { id: 'stranger', author: { name: 'Dana', emailAddress: 'dana@x' } } }],
      ])
      assert.deepStrictEqual(yield* host.madeBy(prj, 'fixed'), { id: '7', login: 'ci-fixer', name: 'CI fixer', bot: true })
      assert.isFalse((yield* host.madeBy(prj, 'mine'))?.bot)
      assert.deepStrictEqual(yield* host.madeBy(prj, 'stranger'), { id: 'dana@x', login: 'Dana', name: 'Dana', bot: false })
    }),
  )

  it('compares versions part by part', () => {
    assert.isTrue(dc.atLeast('8.15.0', [8, 15]))
    assert.isTrue(dc.atLeast('9.0', [8, 15]))
    assert.isFalse(dc.atLeast('8.9.12', [8, 15]))
    assert.isFalse(dc.atLeast('eight', [8, 15]))
  })

  it.effect('merges the head it saw, at the version it read, in the first way the repository allows', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        ['GET', PULL, { json: pr({ draft: false }) }],
        ['GET', `${MY}/settings/pull-requests`, settings({ id: 'no-ff', enabled: true, flag: '--no-ff', name: 'Merge commit' })],
        ['POST', `${PULL}/merge?version=3`, { json: pr({ state: 'MERGED', version: 4 }) }],
      ])
      const merged = yield* host.merge(prj, yield* host.change(prj, 101))
      assert.strictEqual(merged.state, 'merged')
      // The way the repository chose, not Althar's first.
      assert.deepStrictEqual(sent.find((request) => request.method === 'POST')?.body, { strategyId: 'no-ff' })
      // A choice that is off leaves Althar's order.
      const off = center([
        ['GET', PULL, { json: pr({ draft: false }) }],
        ['GET', `${MY}/settings/pull-requests`, settings({ id: 'rebase-ff-only', enabled: false })],
        ['POST', `${PULL}/merge?version=3`, { json: pr({ state: 'MERGED', version: 4 }) }],
      ])
      yield* off.host.merge(prj, yield* host.change(prj, 101))
      assert.deepStrictEqual(off.sent.find((request) => request.method === 'POST')?.body, { strategyId: 'squash' })
      const moved = center([['GET', PULL, { json: pr({ fromRef: ref('feature-ABC-123', '0123456789abcdef0123456789abcdef01234567') }) }]])
      const error = yield* Effect.flip(
        moved.host.merge(prj, { ...merged, state: 'open', headSha: 'babecafebabecafebabecafebabecafebabecafe' }),
      )
      // The runtime reads a 409 as "changed since you looked", as it does GitHub's.
      assert.deepInclude(error, { reason: 'rejected', status: 409 })
      assert.isFalse(moved.sent.some((request) => request.method === 'POST'))
    }),
  )

  it.effect('says a merge was never sent where what it reads first failed, or refused where why can’t be read', () =>
    Effect.gen(function* () {
      const down = { status: 503, json: {} }
      const seen = yield* center([['GET', PULL, { json: pr() }]]).host.change(prj, 101)
      const read: Array<Route> = [['GET', PULL, { json: pr() }]]
      const settled: Array<Route> = [...read, ['GET', `${MY}/settings/pull-requests`, settings()]]
      const undone = (routes: ReadonlyArray<Route>) =>
        Effect.map(Effect.flip(center(routes).host.merge(prj, seen)), (error) => [error.reason, error.undone])
      assert.deepStrictEqual(yield* undone([['GET', PULL, down]]), ['unreachable', true])
      assert.deepStrictEqual(yield* undone([...read, ['GET', `${MY}/settings/pull-requests`, down]]), ['unreachable', true])
      const merge = `${PULL}/merge?version=3`
      assert.deepStrictEqual(yield* undone([...settled, ['POST', merge, down]]), ['unreachable', undefined])
      const refused: Route = ['POST', merge, { status: 409, json: {} }]
      assert.deepStrictEqual(yield* undone([...settled, refused, ['GET', `${PULL}/merge`, down]]), ['unreachable', true])
    }),
  )

  it.effect('tells a 409 for a pull request changed meanwhile from one Data Center won’t merge, in its own words', () =>
    Effect.gen(function* () {
      const conflict = (message: string) => ({ status: 409, json: { errors: [{ context: null, message, exceptionName: null }] } })
      const outOfDate = center([
        ['GET', PULL, { json: pr({ fromRef: { ...ref('feature-ABC-123', ''), latestCommit: null } }) }],
        ['GET', `${MY}/settings/pull-requests`, { json: {} }],
        ['POST', `${PULL}/merge?version=3`, conflict('You are attempting to modify a pull request based on out-of-date information.')],
        ['GET', `${PULL}/merge`, { json: { canMerge: true, conflicted: false, outcome: 'CLEAN', vetoes: [] } }],
      ])
      const seen = yield* center([['GET', PULL, { json: pr() }]]).host.change(prj, 101)
      assert.deepInclude(yield* Effect.flip(outOfDate.host.merge(prj, seen)), { reason: 'rejected', status: 409 })
      assert.deepStrictEqual(outOfDate.sent.find((request) => request.method === 'POST')?.body, {})
      const vetoed = center([
        ['GET', PULL, { json: pr() }],
        ['GET', `${MY}/settings/pull-requests`, settings()],
        ['POST', `${PULL}/merge?version=3`, conflict('Merging the pull request has been vetoed.')],
        [
          'GET',
          `${PULL}/merge`,
          {
            json: {
              canMerge: false,
              conflicted: false,
              outcome: 'CLEAN',
              vetoes: [
                { summaryMessage: 'Not all required builds are successful yet', detailedMessage: 'You need 1 more successful build.' },
                { summaryMessage: 'Requires approvals' },
                {},
              ],
            },
          },
        ],
      ])
      const refused = yield* Effect.flip(vetoed.host.merge(prj, seen))
      assert.deepInclude(refused, { reason: 'rejected', message: 'You need 1 more successful build. Requires approvals' })
      assert.isUndefined(refused.status)
      const conflicted = center([
        ['GET', PULL, { json: pr() }],
        ['GET', `${MY}/settings/pull-requests`, settings()],
        ['POST', `${PULL}/merge?version=3`, conflict('The pull request has conflicts and cannot be merged.')],
        ['GET', `${PULL}/merge`, { json: { canMerge: false, conflicted: true, outcome: 'CONFLICTED' } }],
      ])
      assert.strictEqual(
        (yield* Effect.flip(conflicted.host.merge(prj, seen))).message,
        'The pull request has conflicts and cannot be merged.',
      )
    }),
  )

  it('reads a build’s state', () => {
    assert.strictEqual(dc.buildState('SUCCESSFUL'), 'passed')
    assert.strictEqual(dc.buildState('FAILED'), 'failed')
    assert.strictEqual(dc.buildState('INPROGRESS'), 'running')
    assert.strictEqual(dc.buildState('CANCELLED'), 'cancelled')
    assert.strictEqual(dc.buildState('UNKNOWN'), 'neutral')
  })

  it.effect('reads the head’s build statuses, every page, and keeps no logs', () =>
    Effect.gen(function* () {
      const build = (key: string, state: string, overrides: Record<string, unknown> = {}) => ({
        key,
        name: `${key} build`,
        state,
        url: `https://bamboo.example.com/browse/${key}`,
        description: 'A description of the build goes here',
        dateAdded: 1587533099278,
        ...overrides,
      })
      const { host, sent } = center([
        [
          'GET',
          `${SERVER}/rest/build-status/latest/commits/babecafe?limit=100&start=0`,
          { json: page([build('TEST-REP3', 'FAILED'), build('TEST-REP4', 'INPROGRESS', { name: null, url: null, description: '' })], 2) },
        ],
        ['GET', `${SERVER}/rest/build-status/latest/commits/babecafe?limit=100&start=2`, { json: page([build('DEPLOY', 'SUCCESSFUL')]) }],
      ])
      assert.deepStrictEqual(yield* host.checks(prj, 'babecafe'), [
        {
          id: 'status:TEST-REP3',
          name: 'TEST-REP3 build',
          state: 'failed',
          url: 'https://bamboo.example.com/browse/TEST-REP3',
          summary: 'A description of the build goes here',
        },
        { id: 'status:TEST-REP4', name: 'TEST-REP4', state: 'running', url: null, summary: null },
        {
          id: 'status:DEPLOY',
          name: 'DEPLOY build',
          state: 'passed',
          url: 'https://bamboo.example.com/browse/DEPLOY',
          summary: 'A description of the build goes here',
        },
      ])
      assert.lengthOf(sent, 2)
      assert.isNull(yield* host.checkLog(prj, { id: 'status:TEST-REP3', name: 'TEST-REP3', state: 'failed', url: null, summary: null }))
    }),
  )

  const reply = (id: number, author: object, updatedDate: number, comments: ReadonlyArray<object> = []) => ({
    properties: { key: 'value' },
    id,
    version: 1,
    text: `Comment ${id}`,
    author,
    createdDate: updatedDate,
    updatedDate,
    comments,
    tasks: [],
    severity: 'NORMAL',
    state: 'OPEN',
    permittedOperations: { editable: true, deletable: true },
  })
  const at = (iso: string) => Date.parse(iso)
  const activities = page([
    { id: 5, createdDate: at('2026-10-01T10:30:00Z'), user: jane, action: 'REVIEWED' },
    { id: 4, createdDate: at('2026-10-01T10:20:00Z'), user: tom, action: 'APPROVED' },
    {
      id: 3,
      createdDate: at('2026-10-01T10:10:00Z'),
      user: tom,
      action: 'COMMENTED',
      commentAction: 'REPLIED',
      comment: reply(12, tom, at('2026-10-01T10:10:00Z')),
    },
    {
      id: 2,
      createdDate: at('2026-10-01T09:00:00Z'),
      user: jane,
      action: 'COMMENTED',
      commentAction: 'ADDED',
      comment: reply(11, jane, at('2026-10-01T09:00:00Z'), [
        reply(12, tom, at('2026-10-01T10:10:00Z'), [reply(13, bot, at('2026-10-01T10:15:00Z'))]),
        { ...reply(14, jane, at('2026-10-01T10:16:00Z')), pending: true },
      ]),
      commentAnchor: { line: 1, lineType: 'CONTEXT', fileType: 'FROM', path: 'path/to/file', srcPath: 'path/to/file' },
    },
    {
      id: 1,
      createdDate: at('2026-10-01T08:00:00Z'),
      user: jane,
      action: 'COMMENTED',
      commentAction: 'ADDED',
      comment: { ...reply(10, jane, at('2026-10-01T08:00:00Z')), text: null, comments: undefined },
      commentAnchor: null,
    },
    { id: 0, createdDate: at('2026-10-01T07:00:00Z'), user: tom, action: 'RESCOPED', fromHash: 'abcde', added: { commits: [], total: 0 } },
  ])
  const writes = (user: { readonly name: string }, yes: ReadonlyArray<object>): Route => [
    'GET',
    `${DC}/users?filter=${user.name}&permission=REPO_WRITE&permission.projectKey=PRJ&permission.repositorySlug=my-repo&limit=100`,
    { json: page(yes) },
  ]

  it.effect('reads what was said since a cursor: each comment in its top-level comment’s thread, and the verdicts', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        ['GET', `${PULL}/activities?limit=100&start=0`, { json: activities }],
        writes(tom, [tom]),
        writes(bot, []),
        writes(jane, [{ ...jane, id: 999 }]),
      ])
      const said = yield* host.activity(prj, 101, '2026-10-01T10:00:00.000Z')
      assert.deepStrictEqual(
        said.comments.map((one) => [one.id, one.author.login, one.author.bot, one.member, one.threadId, one.path, one.line, one.at]),
        [
          ['12', 'tom', false, true, '11', 'path/to/file', 1, '2026-10-01T10:10:00.000Z'],
          ['13', 'bot-prj-1', true, false, '11', 'path/to/file', 1, '2026-10-01T10:15:00.000Z'],
        ],
      )
      assert.strictEqual(said.comments[0]?.url, `${prj.webUrl}/pull-requests/101/overview?commentId=12`)
      assert.deepStrictEqual(
        said.reviews.map((review) => [review.id, review.verdict, review.author.login, review.member, review.at]),
        [
          ['4', 'approved', 'tom', true, '2026-10-01T10:20:00.000Z'],
          ['5', 'changes_requested', 'jcitizen', false, '2026-10-01T10:30:00.000Z'],
        ],
      )
      assert.strictEqual(said.cursor, '2026-10-01T10:30:00.000Z')
      assert.lengthOf(
        sent.filter((request) => request.url.includes('permission=REPO_WRITE')),
        3,
      )
    }),
  )

  it.effect('says a time past what one can be is an answer it can’t read', () =>
    Effect.gen(function* () {
      const past = 1e17
      const heard = (one: object) =>
        center([['GET', `${PULL}/activities?limit=100&start=0`, { json: page([one]) }]]).host.activity(prj, 101, null)
      const said = { id: 1, createdDate: 0, user: jane, action: 'COMMENTED', commentAction: 'ADDED' }
      const failed = [
        yield* Effect.flip(center([['GET', PULL, { json: pr({ updatedDate: past }) }]]).host.change(prj, 101)),
        yield* Effect.flip(center([['GET', PULL, { json: pr({ closedDate: past }) }]]).host.change(prj, 101)),
        yield* Effect.flip(heard({ ...said, createdDate: past, action: 'APPROVED' })),
        yield* Effect.flip(heard({ ...said, comment: reply(1, jane, 0, [reply(2, tom, past)]) })),
      ]
      assert.deepStrictEqual(
        failed.map((error) => [error.reason, error.message.split('\n')[0]]),
        failed.map(() => ['invalid_response', 'Invalid time value']),
      )
    }),
  )

  it.effect('hears a reply since the cursor in a thread begun before the activities read, by finding its top-level comment', () =>
    Effect.gen(function* () {
      const replied = (id: number, comment: number, when: string) => ({
        id,
        createdDate: at(when),
        user: tom,
        action: 'COMMENTED',
        commentAction: 'REPLIED',
        comment: reply(comment, tom, at(when)),
      })
      // The thread's own ADDED activity is past the thousand read: only the replies to it are among them.
      const recent = page([
        replied(42, 31, '2026-10-01T10:40:00Z'),
        replied(41, 33, '2026-10-01T10:35:00Z'),
        replied(40, 29, '2026-10-01T10:30:00Z'),
        replied(39, 25, '2026-10-01T09:00:00Z'),
      ])
      const top = {
        ...reply(30, jane, at('2026-09-01T09:00:00Z'), [
          reply(32, tom, at('2026-10-01T10:30:00Z'), [reply(31, tom, at('2026-10-01T10:40:00Z'))]),
          reply(33, bot, at('2026-10-01T10:35:00Z')),
        ]),
        // The reference describes a path in parts; an answer gives it as text.
        anchor: { line: 7, lineType: 'ADDED', fileType: 'TO', path: { components: ['src', 'limit.ts'], name: 'limit.ts' } },
      }
      const { host, sent } = center([
        ['GET', `${PULL}/activities?limit=100&start=0`, { json: recent }],
        ['GET', `${PULL}/comments/31`, { json: { ...reply(31, tom, at('2026-10-01T10:40:00Z')), parent: { id: 32 } } }],
        ['GET', `${PULL}/comments/32`, { json: { ...reply(32, tom, at('2026-10-01T10:30:00Z')), parent: { id: 30 } } }],
        ['GET', `${PULL}/comments/30`, { json: top }],
        // A reply deleted since is passed over.
        ['GET', `${PULL}/comments/29`, { status: 404, json: { errors: [{ message: 'Comment 29 does not exist.' }] } }],
        writes(tom, [tom]),
        writes(bot, []),
      ])
      const said = yield* host.activity(prj, 101, '2026-10-01T10:00:00.000Z')
      assert.deepStrictEqual(
        said.comments.map((one) => [one.id, one.author.login, one.threadId, one.path, one.line]),
        [
          ['32', 'tom', '30', 'src/limit.ts', 7],
          ['33', 'bot-prj-1', '30', 'src/limit.ts', 7],
          ['31', 'tom', '30', 'src/limit.ts', 7],
        ],
      )
      // The thread is read once for its two replies, and a reply before the cursor isn't looked for.
      assert.deepStrictEqual(
        sent.filter((request) => request.url.includes('/comments/')).map((request) => request.url.slice(PULL.length)),
        ['/comments/31', '/comments/32', '/comments/30', '/comments/29'],
      )
    }),
  )

  it.effect('reads every page of activity from the start without a cursor', () =>
    Effect.gen(function* () {
      const { host } = center([
        [
          'GET',
          `${PULL}/activities?limit=100&start=0`,
          { json: { ...activities, values: activities.values.slice(0, 3), isLastPage: false, nextPageStart: 3 } },
        ],
        ['GET', `${PULL}/activities?limit=100&start=3`, { json: { ...activities, values: activities.values.slice(3) } }],
        writes(jane, [jane]),
        writes(tom, []),
        writes(bot, []),
      ])
      const said = yield* host.activity(prj, 101, null)
      assert.deepStrictEqual(
        said.comments.map((one) => [one.id, one.threadId, one.member, one.body]),
        [
          ['10', '10', true, ''],
          ['11', '11', true, 'Comment 11'],
          ['12', '11', false, 'Comment 12'],
          ['13', '11', false, 'Comment 13'],
        ],
      )
      assert.isNull(said.comments[0]?.path)
      assert.strictEqual(said.reviews.length, 2)
      const quiet = center([['GET', `${PULL}/activities?limit=100&start=0`, { json: page([]) }]])
      assert.deepStrictEqual(yield* quiet.host.activity(prj, 101, '2026-10-01T10:00:00.000Z'), {
        comments: [],
        reviews: [],
        cursor: '2026-10-01T10:00:00.000Z',
      })
    }),
  )

  it.effect('replies in a thread, or in the conversation', () =>
    Effect.gen(function* () {
      const { host, sent } = center([['POST', `${PULL}/comments`, { status: 201, json: reply(20, jane, at('2026-10-01T11:00:00Z')) }]])
      assert.deepInclude(yield* host.reply(prj, 101, { body: 'Done', threadId: '11' }), {
        threadId: '11',
        member: true,
        body: 'Comment 20',
      })
      assert.deepStrictEqual(sent[0]?.body, { text: 'Done', parent: { id: 11 } })
      assert.strictEqual((yield* host.reply(prj, 101, { body: 'Done', threadId: null })).threadId, '20')
      assert.deepStrictEqual(sent[1]?.body, { text: 'Done' })
    }),
  )

  it.effect('pushes over HTTPS with the access token as a bearer header', () =>
    Effect.gen(function* () {
      const target = yield* center([]).host.pushTarget(prj)
      assert.deepStrictEqual(target, { url: `${SERVER}/scm/prj/my-repo.git`, header: 'Authorization: Bearer BBDC-t' })
    }),
  )
})

describe('Bitbucket listing pull requests', () => {
  it.effect('asks Cloud for them in its query language, with their participants, and reads where those left them', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', `${CLOUD}/user`, { json: vincent }],
        [
          'GET',
          /\/pullrequests\?/,
          {
            json: {
              values: [
                pull({
                  participants: [
                    { approved: false, state: 'changes_requested' },
                    { approved: true, state: 'approved' },
                  ],
                }),
                pull({ id: 553, draft: false, participants: [{ approved: true, state: 'approved' }] }),
                pull({ id: 554, state: 'DECLINED' }),
              ],
              next: `${ACE}/pullrequests?page=2`,
            },
          },
        ],
      ])
      const list = yield* host.listChanges(ace, {
        state: 'closed',
        author: 'Mitch McCue',
        text: 'settings',
        reviewRequested: true,
        draft: false,
        limit: 3,
      })
      const asked = new URL(sent.find((one) => one.url.includes('/pullrequests'))?.url ?? '')
      assert.deepStrictEqual(asked.searchParams.getAll('state'), ['DECLINED', 'SUPERSEDED'])
      assert.deepInclude(Object.fromEntries(asked.searchParams), { pagelen: '3', sort: '-updated_on', fields: '+values.participants' })
      assert.strictEqual(
        asked.searchParams.get('q'),
        `author.nickname = "Mitch McCue" AND title ~ "settings" AND reviewers.uuid = "${vincent.uuid}" AND draft = false`,
      )
      assert.isTrue(list.more)
      assert.deepStrictEqual(
        list.changes.map((change) => [change.number, change.state, change.reviewDecision, change.body]),
        [
          [552, 'open', 'changes_requested', ''],
          [553, 'open', 'approved', ''],
          [554, 'closed', null, ''],
        ],
      )
    }),
  )

  it.effect('names the scope Cloud needs where it refuses', () =>
    Effect.gen(function* () {
      const { host } = cloud([
        [
          'GET',
          /\/pullrequests\?/,
          { status: 403, json: { type: 'error', error: { message: 'Your credentials lack one or more required privilege scopes.' } } },
        ],
      ])
      assert.deepInclude(yield* Effect.flip(host.listChanges(ace, { state: 'open', limit: 30 })), {
        reason: 'forbidden',
        scope: 'read:pullrequest:bitbucket',
      })
    }),
  )

  it.effect('asks Data Center by role and filter text, keeps those with the words in the title, and drafts as asked', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        whoami('jcitizen'),
        ['GET', /\/pull-requests\?.*start=100$/, { json: page([pr({ id: 105, draft: false, title: 'Not it' })]) }],
        [
          'GET',
          /\/pull-requests\?/,
          {
            json: page(
              [
                pr({ updatedDate: 1359085920000 }),
                pr({
                  id: 102,
                  draft: false,
                  title: 'Talking Nerdy again',
                  updatedDate: 1359095920000,
                  reviewers: [{ user: jane, status: 'NEEDS_WORK' }],
                }),
                pr({ id: 103, draft: false, title: 'Something else', description: 'Talking nerdy, only here' }),
                pr({ id: 104, draft: false, fromRef: ref('fix', 'cafe', '~JANE') }),
              ],
              100,
            ),
          },
        ],
      ])
      const list = yield* host.listChanges(prj, {
        state: 'all',
        author: 'tom',
        text: 'Talking Nerdy',
        reviewRequested: true,
        draft: false,
        limit: 5,
      })
      const asked = new URL(sent.find((one) => one.url.includes('/pull-requests'))?.url ?? '')
      assert.deepStrictEqual(Object.fromEntries(asked.searchParams), {
        state: 'ALL',
        order: 'NEWEST',
        limit: '100',
        start: '0',
        'role.1': 'AUTHOR',
        'username.1': 'tom',
        'role.2': 'REVIEWER',
        'username.2': 'jcitizen',
        filterText: 'talking nerdy',
      })
      // Newest change first, from both pages; the draft, and the one with the words only in its description, left out.
      assert.deepStrictEqual(
        list.changes.map((change) => [change.number, change.reviewDecision, change.forkOwner]),
        [
          [102, 'changes_requested', null],
          [104, 'approved', '~JANE'],
        ],
      )
      assert.isFalse(list.more)
      assert.lengthOf(
        sent.filter((one) => one.url.includes('/pull-requests')),
        2,
      )
      // Without words or drafts to keep to, it asks for no more than the limit.
      const over = pr({ state: 'DECLINED', closedDate: 1359075920000 })
      const plain = center([['GET', /\/pull-requests\?/, { json: page([over]) }]])
      const one = yield* plain.host.listChanges(prj, { state: 'closed', limit: 30 })
      assert.strictEqual(one.changes[0]?.endedAt, new Date(1359075920000).toISOString())
      assert.deepInclude(Object.fromEntries(new URL(plain.sent[0]?.url ?? '').searchParams), { state: 'DECLINED', limit: '30' })
      assert.isFalse(one.more)
    }),
  )

  it.effect('reads on past a page with none to keep, so a draft on the next is found', () =>
    Effect.gen(function* () {
      const ready = Array.from({ length: 100 }, (_, at) => pr({ id: 200 + at, draft: false }))
      const { host, sent } = center([
        ['GET', /\/pull-requests\?.*start=0$/, { json: page(ready, 100) }],
        ['GET', /\/pull-requests\?.*start=100$/, { json: page([pr({ id: 301 })]) }],
      ])
      const list = yield* host.listChanges(prj, { state: 'open', draft: true, limit: 30 })
      assert.deepStrictEqual(
        list.changes.map((change) => change.number),
        [301],
      )
      assert.isFalse(list.more)
      assert.lengthOf(sent, 2)
      // Every page without one, within the bound: it stops, and says there may be more.
      const endless = center([['GET', /\/pull-requests\?/, { json: page(ready, 100) }]])
      const none = yield* endless.host.listChanges(prj, { state: 'open', draft: true, limit: 30 })
      assert.deepStrictEqual(none, { changes: [], more: true })
      assert.lengthOf(endless.sent, 10)
    }),
  )
})

describe('Bitbucket Cloud: a pipeline runs again whole, and a declined pull request stays declined', () => {
  it.effect('runs the pipeline again on the same commit and branch, and nothing that isn’t a pipeline', () =>
    Effect.gen(function* () {
      const target = {
        type: 'pipeline_ref_target',
        ref_type: 'branch',
        ref_name: 'feature/x',
        commit: { type: 'commit', hash: 'abc123' },
        selector: { type: 'default' },
      }
      const { host, sent } = cloud([
        ['GET', `${ACE}/pipelines/3025`, { json: { uuid: '{p}', build_number: 3025, target } }],
        ['POST', `${ACE}/pipelines`, { status: 201, json: { uuid: '{q}', build_number: 3026 } }],
      ])
      const check = (id: string) => ({ id, name: 'Pipeline', state: 'failed' as const, url: null, summary: null })
      assert.isTrue(host.capabilities.rerun)
      assert.isTrue(yield* host.rerun(ace, check('pipeline:3025')))
      assert.deepStrictEqual(sent.find((one) => one.method === 'POST')?.body, { target })
      // A build status that is no pipeline's is no run to start again.
      assert.isFalse(yield* host.rerun(ace, check('status:jenkins')))
      assert.lengthOf(
        sent.filter((one) => one.method === 'POST'),
        1,
      )
      const refusing = cloud([
        ['GET', `${ACE}/pipelines/3025`, { json: { uuid: '{p}', target } }],
        ['POST', `${ACE}/pipelines`, { status: 403, json: { error: { message: 'Forbidden' } } }],
      ])
      assert.strictEqual((yield* Effect.flip(refusing.host.rerun(ace, check('pipeline:3025')))).reason, 'forbidden')
    }),
  )

  it.effect('declares it cannot reopen, and refuses in Bitbucket’s own words, sending nothing', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([['GET', PR, { json: pull({ state: 'DECLINED' }) }]])
      assert.isFalse(host.capabilities.reopen)
      const refused = yield* Effect.flip(host.reopenChange(ace, yield* host.change(ace, 552)))
      assert.deepInclude(refused, { reason: 'rejected' })
      assert.include(refused.message, 'declined')
      assert.isFalse(sent.some((one) => one.method !== 'GET'))
    }),
  )
})

describe('Bitbucket Data Center: reopening, and whose builds they are', () => {
  it.effect('opens a declined pull request at the version it read, and says a merged one can’t be', () =>
    Effect.gen(function* () {
      assert.isTrue(center([]).host.capabilities.reopen)
      const { host, sent } = center([
        ['GET', PULL, { json: pr({ state: 'DECLINED', version: 4 }) }],
        ['POST', `${PULL}/reopen?version=4`, { json: pr({ state: 'OPEN', version: 5 }) }],
      ])
      const reopened = yield* host.reopenChange(prj, yield* host.change(prj, 101))
      assert.strictEqual(reopened.state, 'open')
      assert.strictEqual(sent.filter((one) => one.method === 'POST').length, 1)
      const open = center([['GET', PULL, { json: pr() }]])
      assert.strictEqual((yield* open.host.reopenChange(prj, reopened)).state, 'open')
      assert.isFalse(open.sent.some((one) => one.method === 'POST'))
      const merged = center([['GET', PULL, { json: pr({ state: 'MERGED' }) }]])
      assert.deepInclude(yield* Effect.flip(merged.host.reopenChange(prj, reopened)), { reason: 'rejected' })
    }),
  )

  it.effect('declares it runs no build again, and says whose build it is with its page', () =>
    Effect.gen(function* () {
      const { host, sent } = center([])
      assert.isFalse(host.capabilities.rerun)
      const refused = yield* Effect.flip(
        host.rerun(prj, { id: 'status:build', name: 'build', state: 'failed', url: 'https://ci.example.com/job/7', summary: null }),
      )
      assert.deepInclude(refused, { reason: 'rejected' })
      assert.include(refused.message, 'another service')
      assert.include(refused.message, 'https://ci.example.com/job/7')
      assert.lengthOf(sent, 0)
    }),
  )
})

describe('Bitbucket bringing a pull request’s branch up to date', () => {
  type Merge = NonNullable<Parameters<typeof makeBitbucketCloud>[0]['merge']>
  const asked: Array<string> = []
  const record: Merge = (merge) => {
    asked.push(
      `${merge.into.target.url} ${merge.into.branch}@${merge.into.head} <- ${merge.from.target.url} ${merge.from.branch} push=${merge.push}`,
    )
    return Effect.succeed({ outcome: 'updated', head: 'merged' })
  }
  const never: Merge = () => Effect.die('merged')
  const cloudMerging = (routes: ReadonlyArray<Route>, merge: Merge) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: makeBitbucketCloud({
        fetch,
        apiUrl: CLOUD,
        webUrl: 'https://bitbucket.org',
        credential: Effect.succeed({ kind: 'bearer', token: 'ATCTT3x' }),
        merge,
      }),
      sent,
    }
  }
  const centerMerging = (routes: ReadonlyArray<Route>, merge: Merge) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: dc.makeBitbucketDataCenter({
        fetch,
        apiUrl: `${DC}/`,
        webUrl: `${SERVER}/`,
        credential: Effect.succeed({ kind: 'bearer', token: 'BBDC-t' }),
        merge,
      }),
      sent,
    }
  }
  const THEIRS = 'babecafebabecafebabecafebabecafebabecafe'

  it.effect('Cloud merges master into the branch in a copy, pushed plainly, with nothing called but the read', () =>
    Effect.gen(function* () {
      asked.length = 0
      const { host, sent } = cloudMerging([['GET', PR, { json: pull() }]], record)
      assert.deepStrictEqual(yield* host.updateBranch(ace, yield* host.change(ace, 552), { expectedHead: '7f9d4e6279c8' }), {
        outcome: 'updated',
        head: 'merged',
      })
      assert.deepStrictEqual(asked, [
        'https://bitbucket.org/atlassian/atlassian-connect-express.git ONECLOUD-13657/add-on-settings@7f9d4e6279c8 <- https://bitbucket.org/atlassian/atlassian-connect-express.git master push=true',
      ])
      assert.isTrue(sent.every((one) => one.method === 'GET'))
    }),
  )

  it.effect('Cloud pushes a fork’s branch to the fork, and leaves a moved branch, a gone fork and a declined pull request', () =>
    Effect.gen(function* () {
      const fork = cloudMerging(
        [['GET', PR, { json: pull({ source: { ...pull().source, repository: { type: 'repository', full_name: 'stranger/ace' } } }) }]],
        (merge) =>
          Effect.succeed(
            merge.into.target.url.endsWith('stranger/ace.git')
              ? { outcome: 'refused', message: 'remote: Access denied' }
              : { outcome: 'updated', head: 'wrong' },
          ),
      )
      assert.deepStrictEqual(yield* fork.host.updateBranch(ace, yield* fork.host.change(ace, 552), { expectedHead: '7f9d4e6279c8' }), {
        outcome: 'no_access',
        reason: 'remote: Access denied',
      })
      const gone = cloudMerging([['GET', PR, { json: pull({ source: { ...pull().source, repository: null } }) }]], never)
      assert.strictEqual(
        (yield* gone.host.updateBranch(ace, yield* gone.host.change(ace, 552), { expectedHead: '7f9d4e6279c8' })).outcome,
        'no_access',
      )
      const moved = cloudMerging(
        [['GET', PR, { json: pull({ source: { ...pull().source, commit: { hash: 'ffffffffffff', type: 'commit' } } }) }]],
        never,
      )
      assert.deepStrictEqual(yield* moved.host.updateBranch(ace, yield* moved.host.change(ace, 552), { expectedHead: '7f9d4e6279c8' }), {
        outcome: 'moved',
        head: 'ffffffffffff',
      })
      const declined = cloudMerging([['GET', PR, { json: pull({ state: 'DECLINED' }) }]], never)
      assert.deepInclude(
        yield* Effect.flip(declined.host.updateBranch(ace, yield* declined.host.change(ace, 552), { expectedHead: '7f9d4e6279c8' })),
        { reason: 'rejected' },
      )
    }),
  )

  it.effect('Data Center merges in a copy by its own clone URL and bearer header, and a fork goes to the fork’s project', () =>
    Effect.gen(function* () {
      asked.length = 0
      const own = centerMerging([['GET', PULL, { json: pr() }]], record)
      assert.deepStrictEqual(yield* own.host.updateBranch(prj, yield* own.host.change(prj, 101), { expectedHead: THEIRS }), {
        outcome: 'updated',
        head: 'merged',
      })
      assert.deepStrictEqual(asked, [
        `${SERVER}/scm/prj/my-repo.git feature-ABC-123@${THEIRS} <- ${SERVER}/scm/prj/my-repo.git master push=true`,
      ])
      const targets: Array<string> = []
      const fork = centerMerging([['GET', PULL, { json: pr({ fromRef: ref('feature-ABC-123', THEIRS, '~STRANGER') }) }]], (merge) => {
        targets.push(merge.into.target.url)
        return Effect.succeed({ outcome: 'refused', message: 'remote: You do not have write permission' })
      })
      assert.strictEqual(
        (yield* fork.host.updateBranch(prj, yield* fork.host.change(prj, 101), { expectedHead: THEIRS })).outcome,
        'no_access',
      )
      assert.deepStrictEqual(targets, [`${SERVER}/scm/~stranger/my-repo.git`])
      const moved = centerMerging([['GET', PULL, { json: pr({ fromRef: ref('feature-ABC-123', 'ffffffffffffffff') }) }]], never)
      assert.deepStrictEqual(yield* moved.host.updateBranch(prj, yield* moved.host.change(prj, 101), { expectedHead: THEIRS }), {
        outcome: 'moved',
        head: 'ffffffffffffffff',
      })
      const merged = centerMerging([['GET', PULL, { json: pr({ state: 'MERGED' }) }]], never)
      assert.deepInclude(yield* Effect.flip(merged.host.updateBranch(prj, yield* merged.host.change(prj, 101), { expectedHead: THEIRS })), {
        reason: 'rejected',
      })
    }),
  )
})

describe('Bitbucket Cloud’s repositories, for cloning one or making one', () => {
  const WORKSPACES = `${CLOUD}/user/workspaces?pagelen=100`
  const access = (slug: string, name: string) => ({
    type: 'workspace_access',
    administrator: false,
    workspace: { type: 'workspace_base', uuid: `{${slug}}`, slug, name },
  })
  const listed = (workspace: string) => `${CLOUD}/repositories/${workspace}?role=member&sort=-updated_on&pagelen=100`
  const reached = (full: string, overrides: Record<string, unknown> = {}) => ({
    type: 'repository',
    full_name: full,
    description: '',
    is_private: true,
    updated_on: '2026-10-07T06:22:22.583123+00:00',
    links: { html: { href: `https://bitbucket.org/${full}` } },
    ...overrides,
  })
  const made = (full: string) => ({
    type: 'repository',
    uuid: '{5c8b7a3e-0000-4000-8000-000000000001}',
    full_name: full,
    name: 'Atlas Maps',
    mainbranch: null,
    links: { html: { href: `https://bitbucket.org/${full}` } },
  })

  it.effect('slugs a name as Bitbucket does', () =>
    Effect.sync(() => {
      assert.strictEqual(slugOf('Atlas Maps'), 'atlas-maps')
      assert.strictEqual(slugOf('  --My  Repo!! v2.0_final-- '), 'my-repo-v2.0_final')
      assert.strictEqual(slugOf('Café — déjà'), 'caf-d-j')
      assert.strictEqual(slugOf('!!!'), '')
    }),
  )

  it.effect('lists each workspace’s repositories, every page by its link, last updated first across them', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', WORKSPACES, { json: { values: [access('meridian', 'Meridian')], next: `${WORKSPACES}&page=2` } }],
        ['GET', `${WORKSPACES}&page=2`, { json: { values: [access('you', 'You')] } }],
        [
          'GET',
          listed('meridian'),
          { json: { values: [reached('meridian/api', { description: 'The API' })], next: `${listed('meridian')}&page=2` } },
        ],
        [
          'GET',
          `${listed('meridian')}&page=2`,
          // A next page off Bitbucket's API isn't followed: the credential goes with it.
          {
            json: {
              values: [reached('meridian/old', { updated_on: '2025-01-01T00:00:00+00:00' })],
              next: 'https://elsewhere.example/2.0/x',
            },
          },
        ],
        [
          'GET',
          listed('you'),
          { json: { values: [reached('you/dotfiles', { is_private: false, updated_on: '2026-10-09T00:00:00+00:00' })] } },
        ],
      ])
      assert.deepStrictEqual(yield* host.repositories(), [
        {
          path: ['you', 'dotfiles'],
          description: null,
          private: false,
          pushedAt: '2026-10-09T00:00:00+00:00',
          webUrl: 'https://bitbucket.org/you/dotfiles',
          archived: false,
        },
        {
          path: ['meridian', 'api'],
          description: 'The API',
          private: true,
          pushedAt: '2026-10-07T06:22:22.583123+00:00',
          webUrl: 'https://bitbucket.org/meridian/api',
          archived: false,
        },
        {
          path: ['meridian', 'old'],
          description: null,
          private: true,
          pushedAt: '2025-01-01T00:00:00+00:00',
          webUrl: 'https://bitbucket.org/meridian/old',
          archived: false,
        },
      ])
      assert.isFalse(sent.some((request) => new URL(request.url).host === 'elsewhere.example'))
    }),
  )

  it.effect('says each workspace the account is a member of, as a place to make a repository', () =>
    Effect.gen(function* () {
      const { host } = cloud([['GET', WORKSPACES, { json: { values: [access('you', 'You'), access('meridian', 'Meridian')] } }]])
      assert.deepStrictEqual(yield* host.owners(), [
        { id: 'you', name: 'You', kind: 'workspace' },
        { id: 'meridian', name: 'Meridian', kind: 'workspace' },
      ])
    }),
  )

  it.effect('makes an empty repository at the slug of its name, read back as Bitbucket made it', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([['POST', `${CLOUD}/repositories/meridian/atlas-maps`, { json: made('meridian/atlas-maps') }]])
      assert.deepStrictEqual(
        yield* host.createRepository({
          owner: { id: 'meridian', name: 'Meridian', kind: 'workspace' },
          name: 'Atlas Maps',
          private: true,
          description: 'Maps',
        }),
        {
          id: '{5c8b7a3e-0000-4000-8000-000000000001}',
          path: ['meridian', 'atlas-maps'],
          defaultBranch: 'main',
          webUrl: 'https://bitbucket.org/meridian/atlas-maps',
          canPush: true,
          merges: [],
        },
      )
      assert.deepStrictEqual(sent[0]?.body, { scm: 'git', name: 'Atlas Maps', is_private: true, description: 'Maps' })
      // A name with nothing to make a slug of is refused before Bitbucket is asked.
      const nothing = yield* Effect.flip(
        host.createRepository({ owner: { id: 'meridian', name: 'Meridian', kind: 'workspace' }, name: '!!!', private: true }),
      )
      assert.strictEqual(nothing.reason, 'rejected')
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('refuses a slug taken, in Bitbucket’s words, and a workspace the account may not make one in', () =>
    Effect.gen(function* () {
      const meridian = { id: 'meridian', name: 'Meridian', kind: 'workspace' } as const
      const { host } = cloud([
        [
          'POST',
          `${CLOUD}/repositories/meridian/api`,
          { status: 400, json: { type: 'error', error: { message: 'Repository with this Slug and Owner already exists.' } } },
        ],
        [
          'POST',
          `${CLOUD}/repositories/meridian/atlas`,
          {
            status: 403,
            json: { type: 'error', error: { message: 'You do not have permission to create a repository in this workspace.' } },
          },
        ],
        ['POST', `${CLOUD}/repositories/nowhere/atlas`, { status: 404, json: { type: 'error', error: { message: 'Not found' } } }],
      ])
      assert.deepInclude(yield* Effect.flip(host.createRepository({ owner: meridian, name: 'api', private: true })), {
        reason: 'rejected',
        message: 'Repository with this Slug and Owner already exists.',
      })
      assert.deepInclude(yield* Effect.flip(host.createRepository({ owner: meridian, name: 'Atlas', private: true })), {
        reason: 'forbidden',
        message: 'You do not have permission to create a repository in this workspace.',
      })
      assert.deepInclude(
        yield* Effect.flip(
          host.createRepository({ owner: { id: 'nowhere', name: 'Nowhere', kind: 'workspace' }, name: 'atlas', private: true }),
        ),
        { reason: 'forbidden', status: 404 },
      )
    }),
  )
})

describe('Bitbucket Data Center’s repositories, for cloning one or making one', () => {
  const listed = (start: number) => `${DC}/repos?permission=REPO_READ&limit=100&start=${start}`
  const reached = (key: string, slug: string, overrides: Record<string, unknown> = {}) => ({
    slug,
    id: 1,
    name: slug,
    scmId: 'git',
    state: 'AVAILABLE',
    forkable: true,
    project: { key, id: 1, name: key },
    public: false,
    archived: false,
    links: { self: [{ href: `${SERVER}/projects/${key}/repos/${slug}/browse` }] },
    ...overrides,
  })

  it.effect('lists every repository the account can read, page after page, as each says it is', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        ['GET', listed(0), { json: page([reached('PRJ', 'my-repo', { description: 'My repo' })], 25) }],
        [
          'GET',
          listed(25),
          {
            json: page([
              // A server older than 8.0 says nothing of archiving, nor of a description where there is none.
              reached('~DANA', 'scratch', {
                public: true,
                archived: undefined,
                links: { self: [{ href: `${SERVER}/users/dana/repos/scratch/browse` }] },
              }),
              reached('PRJ', 'old', { archived: true, description: '' }),
            ]),
          },
        ],
      ])
      assert.deepStrictEqual(yield* host.repositories(), [
        {
          path: ['PRJ', 'my-repo'],
          description: 'My repo',
          private: true,
          pushedAt: null,
          webUrl: `${SERVER}/projects/PRJ/repos/my-repo`,
          archived: false,
        },
        {
          path: ['~DANA', 'scratch'],
          description: null,
          private: false,
          pushedAt: null,
          webUrl: `${SERVER}/users/dana/repos/scratch`,
          archived: false,
        },
        {
          path: ['PRJ', 'old'],
          description: null,
          private: true,
          pushedAt: null,
          webUrl: `${SERVER}/projects/PRJ/repos/old`,
          archived: true,
        },
      ])
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('says the account’s own project first, then each project it administers', () =>
    Effect.gen(function* () {
      const projects = (start: number) => `${DC}/projects?permission=PROJECT_ADMIN&limit=100&start=${start}`
      const { host } = center([
        whoami('jcitizen', '101'),
        ['GET', `${DC}/users?filter=jcitizen&limit=100`, { json: page([jane]) }],
        ['GET', projects(0), { json: page([{ key: 'PRJ', id: 1, name: 'My Cool Project', type: 'NORMAL' }], 1) }],
        ['GET', projects(1), { json: page([{ key: 'OPS', id: 2, name: 'Operations', type: 'NORMAL' }]) }],
      ])
      assert.deepStrictEqual(yield* host.owners(), [
        { id: '~JCITIZEN', name: 'Jane Citizen', kind: 'user' },
        { id: 'PRJ', name: 'My Cool Project', kind: 'project' },
        { id: 'OPS', name: 'Operations', kind: 'project' },
      ])
      // A service account, unlisted, has its name for its slug.
      const unlisted = center([
        whoami('bot-prj-1'),
        ['GET', /\/users\?filter=/, { json: page([]) }],
        ['GET', projects(0), { json: page([]) }],
      ])
      assert.deepStrictEqual(yield* unlisted.host.owners(), [{ id: '~BOT-PRJ-1', name: 'bot-prj-1', kind: 'user' }])
    }),
  )

  it.effect('makes an empty repository in a project, or the account’s own, read back as Data Center has it', () =>
    Effect.gen(function* () {
      const answer = {
        id: 9,
        slug: 'atlas-maps',
        name: 'Atlas Maps',
        project: { key: 'PRJ' },
        links: { self: [{ href: `${SERVER}/projects/PRJ/repos/atlas-maps/browse` }] },
      }
      const { host, sent } = center([
        ['POST', `${DC}/projects/PRJ/repos`, { status: 201, json: answer }],
        ['GET', `${DC}/projects/PRJ/repos/atlas-maps/default-branch`, { json: { id: 'refs/heads/main', displayId: 'main' } }],
        [
          'GET',
          `${DC}/projects/PRJ/repos/atlas-maps/settings/pull-requests`,
          {
            json: {
              mergeConfig: {
                defaultStrategy: { id: 'squash' },
                strategies: [
                  { id: 'no-ff', enabled: true },
                  { id: 'squash', enabled: true },
                ],
              },
            },
          },
        ],
        [
          'POST',
          `${DC}/projects/~JCITIZEN/repos`,
          { status: 201, json: { id: 10, slug: 'scratch', name: 'scratch', project: { key: '~JCITIZEN' } } },
        ],
      ])
      assert.deepStrictEqual(
        yield* host.createRepository({
          owner: { id: 'PRJ', name: 'My Cool Project', kind: 'project' },
          name: 'Atlas Maps',
          private: true,
          description: 'Maps',
        }),
        {
          id: '9',
          path: ['PRJ', 'atlas-maps'],
          defaultBranch: 'main',
          webUrl: `${SERVER}/projects/PRJ/repos/atlas-maps`,
          canPush: true,
          merges: ['squash', 'merge'],
        },
      )
      assert.deepStrictEqual(sent[0]?.body, { name: 'Atlas Maps', scmId: 'git', public: false, description: 'Maps' })
      // Made, it stays made: what the server won't say after is taken as a new one is.
      assert.deepStrictEqual(
        yield* host.createRepository({ owner: { id: '~JCITIZEN', name: 'Jane Citizen', kind: 'user' }, name: 'scratch', private: false }),
        {
          id: '10',
          path: ['~JCITIZEN', 'scratch'],
          defaultBranch: 'main',
          webUrl: `${SERVER}/projects/~JCITIZEN/repos/scratch`,
          canPush: true,
          merges: [],
        },
      )
      assert.deepStrictEqual(sent.find((request) => request.url === `${DC}/projects/~JCITIZEN/repos`)?.body, {
        name: 'scratch',
        scmId: 'git',
        public: true,
      })
    }),
  )

  it.effect('refuses a name taken, in Data Center’s words, and a project the account may not make one in', () =>
    Effect.gen(function* () {
      const project = { id: 'PRJ', name: 'My Cool Project', kind: 'project' } as const
      const { host } = center([
        whoami('jcitizen', '101'),
        [
          'POST',
          `${DC}/projects/PRJ/repos`,
          { status: 409, json: { errors: [{ context: 'name', message: 'This repository name is already taken.', exceptionName: null }] } },
        ],
        [
          'POST',
          `${DC}/projects/OPS/repos`,
          { status: 401, json: { errors: [{ message: 'You are not permitted to access this resource' }] } },
        ],
        ['POST', `${DC}/projects/GONE/repos`, { status: 404, json: { errors: [{ message: 'Project GONE does not exist.' }] } }],
      ])
      assert.deepInclude(yield* Effect.flip(host.createRepository({ owner: project, name: 'my-repo', private: true })), {
        reason: 'rejected',
        status: 409,
        message: 'This repository name is already taken.',
      })
      // 401 is Data Center's word for an account that may not, while its token still signs it in.
      assert.deepInclude(
        yield* Effect.flip(
          host.createRepository({ owner: { id: 'OPS', name: 'Operations', kind: 'project' }, name: 'atlas', private: true }),
        ),
        { reason: 'forbidden', status: 401 },
      )
      assert.deepInclude(
        yield* Effect.flip(host.createRepository({ owner: { id: 'GONE', name: 'Gone', kind: 'project' }, name: 'atlas', private: true })),
        { reason: 'forbidden', status: 404 },
      )
    }),
  )
})

describe('Bitbucket Cloud, where it says little', () => {
  const seen = { ...changeNumbered(552), headSha: null }
  const QUEUES = `${ACE}/merge-queues?target_branch=master`

  it.effect('has nothing of a pull request with no head, and no author where a commit names none', () =>
    Effect.gen(function* () {
      const { host } = cloud([['GET', `${ACE}/commit/abc`, { json: { author: {} } }]])
      assert.isFalse(yield* host.contains!(ace, seen, 'abc'))
      assert.isNull(yield* host.madeBy!(ace, 'abc'))
    }),
  )

  it.effect('sends back only reviewers it can name, and no words where there are none', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        [
          'GET',
          PR,
          {
            json: pull({
              description: null,
              reviewers: [{ display_name: 'Gone' }, mitch],
              close_source_branch: undefined,
              draft: undefined,
            }),
          },
        ],
        ['PUT', PR, { json: pull() }],
      ])
      yield* host.editChange(ace, seen, { title: 'Renamed' })
      assert.deepStrictEqual(sent.at(-1)?.body, { title: 'Renamed', description: '', reviewers: [{ uuid: mitch.uuid }] })
      yield* host.markReady(ace, seen)
      assert.deepInclude(sent.at(-1)?.body as object, { description: '', reviewers: [{ uuid: mitch.uuid }], draft: false })
    }),
  )

  it.effect('says a pull request is in no queue where its branch has none, and one that merged as it went in is out of it', () =>
    Effect.gen(function* () {
      const none = cloud([
        ['GET', PR, { json: pull({ draft: false }) }],
        ['GET', /diffstat/, { json: { values: [] } }],
        ['GET', QUEUES, { json: { values: [] } }],
      ])
      assert.isFalse((yield* none.host.change(ace, 552, { queue: true })).queued)
      let merged = false
      const landed = cloud([
        ['GET', PR, () => ({ json: pull({ draft: false, state: merged ? 'MERGED' : 'OPEN' }) })],
        ['GET', QUEUES, { json: { values: [{ uuid: '{q1}', state: 'ACTIVE' }] } }],
        ['GET', `${ACE}/refs/branches/master`, { json: { ...master, default_merge_strategy: null, merge_strategies: [] } }],
        ['POST', `${PR}/merge`, () => ((merged = true), { status: 202 })],
      ])
      const after = yield* landed.host.enqueue!(ace, { ...seen, target: 'master' })
      assert.strictEqual(after.state, 'merged')
      assert.notProperty(after, 'queued')
      assert.deepStrictEqual(landed.sent.find((one) => one.method === 'POST')?.body, {})
    }),
  )

  it.effect('merges by the branch’s own way where it can’t by the one asked', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', PR, { json: pull({ draft: false }) }],
        ['GET', `${ACE}/refs/branches/master`, { json: { ...master, merge_strategies: ['merge_commit'] } }],
        ['POST', `${PR}/merge`, { json: {} }],
      ])
      yield* host.merge(ace, seen, { method: 'rebase' })
      assert.deepStrictEqual(sent.find((one) => one.method === 'POST')?.body, { merge_strategy: 'merge_commit' })
    }),
  )

  it.effect('reads one to review from a fork by someone it can’t name, and deletes a branch already gone', () =>
    Effect.gen(function* () {
      const source = { ...pull().source, repository: { full_name: 'dana/ace' } }
      const { host, sent } = cloud([
        [
          'GET',
          PR,
          { json: pull({ source, author: { display_name: 'Dana' }, destination: { branch: { name: 'master' } }, state: 'DECLINED' }) },
        ],
        ['DELETE', /refs\/branches/, { status: 404 }],
      ])
      assert.deepInclude(yield* host.changeToReview(ace, 552), { fork: ['dana', 'ace'], baseSha: null, member: false })
      yield* host.deleteBranch(ace, seen)
      assert.include(sent.at(-1)?.url, '/repositories/dana/ace/refs/branches/')
      const moved = cloud([['GET', PR, { json: pull() }]])
      assert.strictEqual((yield* moved.host.updateBranch(ace, seen, { expectedHead: 'moved' })).outcome, 'moved')
    }),
  )
})

describe('Bitbucket Data Center, where it says little', () => {
  const seen = { ...changeNumbered(101), headSha: null }

  it.effect('has no merge queue, no commit of a pull request with no head, and no branch by a name like another’s', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        ['GET', /\/branches\?filterText=main/, { json: page([{ displayId: 'maintenance', latestCommit: 'abc' }]) }],
      ])
      assert.include((yield* Effect.flip(host.enqueue!(prj, seen))).message, 'no merge queue')
      assert.isFalse(yield* host.contains!(prj, seen, 'abc'))
      assert.lengthOf(sent, 0)
      const none = yield* Effect.flip(host.branchHead!(prj, 'main'))
      assert.deepStrictEqual([none.reason, none.message], ['not_found', 'No branch main'])
    }),
  )

  it.effect('says nothing of its version or auto-merge where the server doesn’t, and leaves none on', () =>
    Effect.gen(function* () {
      const unsaid = center([
        ['GET', `${DC}/application-properties`, { status: 500 }],
        ['GET', PULL, { json: pr() }],
      ])
      assert.deepStrictEqual(yield* unsaid.host.mergeWays(prj, 'master'), { queue: null, autoMerge: false, server: null })
      assert.isFalse((yield* unsaid.host.leaveQueue!(prj, seen)).autoMerge)
      // Read once: what it said, or that it didn't, is kept.
      assert.lengthOf(unsaid.sent, 1)
      const failing = center([whoami('jcitizen'), ['GET', PULL, { json: pr() }], ['GET', `${PULL}/auto-merge`, { status: 500 }]])
      assert.notProperty(yield* failing.host.change(prj, 101, { queue: true }), 'autoMerge')
      const late = center([
        whoami('jcitizen'),
        ['GET', `${PULL}/auto-merge`, { json: {} }],
        ['DELETE', `${PULL}/auto-merge`, { status: 404 }],
      ])
      assert.isFalse((yield* late.host.leaveQueue!(prj, seen)).autoMerge)
      assert.lengthOf(late.sent, 3)
    }),
  )

  it.effect('turns auto-merge on with no way named where the repository allows none', () =>
    Effect.gen(function* () {
      const { host, sent } = center([
        whoami('jcitizen'),
        ['GET', PULL, { json: pr({ draft: false, fromRef: { ...ref('feature', 'x'), latestCommit: undefined } }) }],
        ['GET', `${MY}/settings/pull-requests`, { json: {} }],
        ['POST', `${PULL}/auto-merge`, { json: {} }],
      ])
      assert.deepInclude(yield* host.merge(prj, seen, { auto: true }), { autoMerge: true, headSha: null })
      assert.deepStrictEqual(sent.at(-1)?.body, {})
    }),
  )

  it.effect('sends back what little it has, and reads one to review from a fork by no one', () =>
    Effect.gen(function* () {
      const bare = pr({
        description: undefined,
        reviewers: undefined,
        author: null,
        draft: true,
        fromRef: ref('feature', 'abc', '~DANA'),
        toRef: { ...ref('master', 'def'), latestCommit: undefined },
      })
      const { host, sent } = center([
        ['GET', PULL, { json: bare }],
        ['PUT', PULL, { json: bare }],
        ['GET', `${PULL}/merge`, { json: { canMerge: true } }],
      ])
      yield* host.markReady(prj, seen)
      assert.deepStrictEqual(sent.at(-1)?.body, { version: 3, title: 'Talking Nerdy', description: '', reviewers: [], draft: false })
      yield* host.editChange(prj, seen, {})
      assert.deepStrictEqual(sent.at(-1)?.body, { version: 3, title: 'Talking Nerdy', description: '', reviewers: [], draft: true })
      assert.deepInclude(yield* host.changeToReview(prj, 101), { fork: ['~DANA', 'my-repo'], baseSha: null, member: false })
      assert.deepStrictEqual(yield* host.mergeRules!(prj, seen), { requiredChecks: null, needs: [] })
      assert.strictEqual((yield* host.updateBranch(prj, seen, { expectedHead: 'moved' })).outcome, 'moved')
    }),
  )

  it.effect('never deletes an open one’s branch, and takes one already gone as deleted', () =>
    Effect.gen(function* () {
      const open = center([['GET', PULL, { json: pr() }]])
      assert.strictEqual((yield* Effect.flip(open.host.deleteBranch(prj, seen))).reason, 'rejected')
      assert.lengthOf(open.sent, 1)
      const gone = center([
        ['GET', PULL, { json: pr({ state: 'DECLINED' }) }],
        ['DELETE', /branch-utils/, { status: 404 }],
      ])
      yield* gone.host.deleteBranch(prj, seen)
      assert.lengthOf(gone.sent, 2)
    }),
  )

  it.effect('names the account by its user name, and its own project by it, where the users can’t be read', () =>
    Effect.gen(function* () {
      const { host } = center([
        whoami('jcitizen'),
        ['GET', /\/users\?filter=/, { status: 403 }],
        ['GET', /\/projects\?/, { json: page([]) }],
      ])
      assert.deepStrictEqual(yield* host.owners(), [{ id: '~JCITIZEN', name: 'jcitizen', kind: 'user' }])
      const nameless = center([whoami('jcitizen'), ['GET', /\/users\?filter=/, { json: page([{ ...jane, displayName: undefined }]) }]])
      assert.deepInclude(yield* nameless.host.account, { login: 'jcitizen', name: null })
    }),
  )

  it.effect('reads a list of pull requests no one was asked to review', () =>
    Effect.gen(function* () {
      const { host } = center([['GET', /\/pull-requests\?/, { json: page([pr({ reviewers: undefined })]) }]])
      const { changes } = yield* host.listChanges(prj, { state: 'open', limit: 5 })
      assert.deepStrictEqual(
        changes.map((one) => one.reviewDecision),
        [null],
      )
    }),
  )
})
