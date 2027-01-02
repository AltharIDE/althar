import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { ChangeRequest, Hosting, Product, Repository } from '../../src/model/model'
import { products } from '../../src/products/products'
import { makeFakeService } from '../../src/testing'
import { trackerCapabilities } from '../../src/trackers/trackers'
import { type Route, stubFetch } from '../stub'
import { commentOnIssue, heldHosting, makeBitbucketCloud, makeBitbucketDataCenter, makeGitHub, makeGitLab, makeServiceApi } from '../held'

/*
 * What each code host does its own way, behind its adapter (`Hosting`): what
 * of the model it does otherwise, its words, and the calls Althar makes of its
 * API past the model, each as its host takes it. The runtime asks these, never
 * a host's name (docs/plans/refactor.md, 3.2).
 */

const HOSTS = ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'] as const
type HostProduct = (typeof HOSTS)[number]

const hostingOf = (product: HostProduct): Hosting => heldHosting(product, products[product].hosting!)

const repository: Repository = {
  id: '42',
  path: ['meridian', 'api'],
  defaultBranch: 'main',
  webUrl: 'https://host.test/meridian/api',
  canPush: true,
  merges: ['squash'],
}

const change = (title: string): ChangeRequest =>
  ({ number: 7, title, url: 'https://host.test/meridian/api/pull/7', state: 'open', draft: false }) as unknown as ChangeRequest

/** The connection's API, answering as `routes` say, with what it was sent. */
const apiOf = (product: Product, routes: ReadonlyArray<Route> = []) => {
  const stub = stubFetch(routes)
  const api = makeServiceApi(product, {
    apiUrl: 'https://api.host.test',
    webUrl: 'https://host.test',
    credential: Effect.succeed({ kind: 'bearer', token: 'test-token' }),
    fetch: stub.fetch,
  })
  return { api, sent: stub.sent }
}

const options = {
  apiUrl: 'https://api.host.test',
  webUrl: 'https://host.test',
  credential: Effect.succeed({ kind: 'bearer' as const, token: 'test-token' }),
  fetch: () => Promise.reject(new Error('No request expected')),
}

describe('what a code host does its own way', () => {
  it('is said by each code host, and by no tracker alone', () => {
    for (const info of Object.values(products)) assert.strictEqual(info.hosting !== null, info.host, info.product)
  })

  it('goes with each adapter, and with the fake of its product', () => {
    assert.strictEqual(makeGitHub(options).hosting, products.github.hosting)
    assert.strictEqual(makeGitLab(options).hosting, products.gitlab.hosting)
    assert.strictEqual(makeBitbucketCloud(options).hosting, products.bitbucket_cloud.hosting)
    assert.strictEqual(makeBitbucketDataCenter(options).hosting, products.bitbucket_dc.hosting)
    for (const product of HOSTS) assert.strictEqual(makeFakeService({ product }).hosting, products[product].hosting)
  })

  it('is none for a tracker’s fake, which fails where it is read as a host’s rather than act as one', () => {
    const linear = makeFakeService({ product: 'linear' })
    assert.throws(() => linear.hosting.teams, 'Linear is a tracker, with no hosting')
    // Spread, as a test does to change a capability, it reads nothing.
    assert.strictEqual({ ...linear }.product, 'linear')
  })

  it('says what each does otherwise than the others, as each did when the runtime compared their names', () => {
    const facts = (product: HostProduct) => {
      const {
        service,
        cli,
        allowance,
        scm,
        teams,
        branchChecks,
        ownVerdicts,
        themedPictures,
        mergesAtHead,
        autoMergesAtHead,
        rerunsWhole,
      } = hostingOf(product)
      return {
        service,
        cli,
        allowance,
        ref: hostingOf(product).changeRef(12),
        kept: hostingOf(product).refsKept,
        scm,
        teams,
        branchChecks,
        ownVerdicts,
        themedPictures,
        mergesAtHead,
        autoMergesAtHead,
        rerunsWhole,
        button: hostingOf(product).says.queueButton,
        search: hostingOf(product).calls.search !== undefined,
      }
    }
    assert.deepStrictEqual(facts('github'), {
      service: 'GitHub',
      cli: { tool: 'gh', tokens: 'gho_' },
      allowance: { hourly: 5_000, perMinute: false },
      ref: 'refs/pull/12/head',
      kept: true,
      scm: false,
      teams: true,
      branchChecks: true,
      ownVerdicts: false,
      themedPictures: true,
      mergesAtHead: true,
      autoMergesAtHead: false,
      rerunsWhole: false,
      button: 'Merge when ready',
      search: true,
    })
    assert.deepStrictEqual(facts('gitlab'), {
      service: 'GitLab',
      cli: { tool: 'glab' },
      allowance: { hourly: 3_600, perMinute: true },
      ref: 'refs/merge-requests/12/head',
      kept: true,
      scm: false,
      teams: false,
      branchChecks: false,
      ownVerdicts: true,
      themedPictures: false,
      mergesAtHead: true,
      autoMergesAtHead: true,
      rerunsWhole: false,
      button: 'Set to auto-merge',
      search: true,
    })
    assert.deepStrictEqual(facts('bitbucket_cloud'), {
      service: 'Bitbucket',
      cli: null,
      allowance: { hourly: 1_000, perMinute: false },
      ref: null,
      kept: false,
      scm: false,
      teams: false,
      branchChecks: true,
      ownVerdicts: true,
      themedPictures: false,
      mergesAtHead: false,
      autoMergesAtHead: false,
      rerunsWhole: true,
      button: 'Add to merge queue',
      search: false,
    })
    assert.deepStrictEqual(facts('bitbucket_dc'), {
      service: 'Bitbucket',
      cli: null,
      allowance: { hourly: 1_000, perMinute: false },
      ref: 'refs/pull-requests/12/from',
      kept: false,
      scm: true,
      teams: false,
      branchChecks: true,
      ownVerdicts: true,
      themedPictures: false,
      mergesAtHead: true,
      autoMergesAtHead: false,
      rerunsWhole: false,
      button: 'Add to merge queue',
      search: false,
    })
  })

  it('says why a check doesn’t run again from Althar where only some do, and what a GitHub token needs to push', () => {
    assert.strictEqual(
      hostingOf('github').says.notRerun,
      'only a GitHub Actions job runs again from Althar, and it comes from another service',
    )
    assert.strictEqual(hostingOf('gitlab').says.notRerun, "only a pipeline's job runs again from Althar, and it isn't one")
    assert.strictEqual(hostingOf('bitbucket_cloud').says.notRerun, 'only a Bitbucket pipeline runs again from Althar, and it isn’t one')
    // Data Center's checks are another service's builds, none of which runs again from here.
    assert.isNull(hostingOf('bitbucket_dc').says.notRerun)
    assert.strictEqual(
      hostingOf('github').says.tokenWrites?.('meridian'),
      'a fine-grained token’s Contents: Read and write, made for meridian',
    )
    for (const product of ['gitlab', 'bitbucket_cloud', 'bitbucket_dc'] as const) assert.isNull(hostingOf(product).says.tokenWrites)
  })

  it('reads a repository’s page from its path: a project’s or a person’s on Data Center, with its scm/ or without', () => {
    for (const product of ['github', 'gitlab', 'bitbucket_cloud'] as const)
      assert.deepStrictEqual(hostingOf(product).page('https://host.test', ['group', 'sub', 'api']), {
        path: ['group', 'sub', 'api'],
        url: 'https://host.test/group/sub/api',
      })
    const page = hostingOf('bitbucket_dc').page
    assert.deepStrictEqual(page('https://host.test', ['scm', 'prj', 'api']), {
      path: ['prj', 'api'],
      url: 'https://host.test/projects/PRJ/repos/api',
    })
    assert.deepStrictEqual(page('https://host.test', ['~ada', 'notes']), {
      path: ['~ada', 'notes'],
      url: 'https://host.test/users/ada/repos/notes',
    })
  })

  it('reads a mention of an account as each host writes one, never in code, a quote, an address or a longer handle', () => {
    for (const product of HOSTS) {
      const { mentions } = hostingOf(product)
      assert.isTrue(mentions('@claude fix the failing test', 'claude'), product)
      assert.isTrue(mentions('Could you take this, @Claude?', 'claude'), product)
      assert.isTrue(mentions('Over to you (@claude).', 'claude'), product)
      assert.isTrue(mentions('Asked @claude.\n\n```\n@nobody\n```', 'claude'), product)
      for (const not of [
        'Mail claude@althar.test',
        'See `@claude` in the docs',
        '```\n@claude fix it\n```',
        '> @claude fix the failing test\n\nThat was yesterday.',
        '@claude-review is the other one',
        '@claude.smith asked',
        'Thanks, Claude',
        'https://host.test/@claude',
      ])
        assert.isFalse(mentions(not, 'claude'), `${product}: ${not}`)
    }
    // A GitHub app is mentioned by its name, without `[bot]`; elsewhere a login is its handle as it is.
    assert.isTrue(hostingOf('github').mentions('@claude fix it', 'claude[bot]'))
    assert.isFalse(hostingOf('gitlab').mentions('@claude fix it', 'claude[bot]'))
    assert.isTrue(hostingOf('gitlab').mentions('@project_7_bot_3f9a fix it', 'project_7_bot_3f9a'))
    // Data Center quotes a name with more than a handle's letters.
    assert.isTrue(hostingOf('bitbucket_dc').mentions('@"ci.fixer" take this', 'ci.fixer'))
    assert.isFalse(hostingOf('github').mentions('@"ci.fixer" take this', 'ci.fixer'))
  })

  it('names the coding agents a mention puts to work there, never a review or triage bot', () => {
    const asked = (product: HostProduct, body: string) => {
      const { codingAgents, mentions } = hostingOf(product)
      return codingAgents.find((login) => mentions(body, login)) ?? null
    }
    assert.strictEqual(asked('github', '@claude fix the failing test'), 'claude[bot]')
    assert.strictEqual(asked('github', 'Over to @copilot.'), 'Copilot')
    assert.strictEqual(asked('github', '@codex fix the lint'), 'codex')
    assert.strictEqual(asked('github', '@cursor take this'), 'cursor[bot]')
    assert.isNull(asked('github', '@coderabbitai review'))
    assert.isNull(asked('github', '@gemini-code-assist review'))
    assert.strictEqual(asked('gitlab', '@claude fix the failing test'), 'claude')
    // Bitbucket has none Althar knows: a bot that pushed to the pull request is one there.
    assert.isNull(asked('bitbucket_cloud', '@claude fix the failing test'))
    assert.isNull(asked('bitbucket_dc', '@claude fix the failing test'))
  })
})

describe('the calls a host takes past the model', () => {
  it('find a change in each host’s API', () => {
    const at = (product: HostProduct) => hostingOf(product).calls.change({ ...repository, path: ['meri dian', 'api'] }, 7)
    assert.strictEqual(at('github'), '/repos/meri%20dian/api/pulls/7')
    assert.strictEqual(at('gitlab'), '/projects/42/merge_requests/7')
    assert.strictEqual(at('bitbucket_cloud'), '/repositories/meri%20dian/api/pullrequests/7')
    assert.strictEqual(at('bitbucket_dc'), '/projects/meri%20dian/repos/api/pull-requests/7')
  })

  it.effect('ask GitHub for people and teams at once, and refuse GitLab a reviewer by name', () =>
    Effect.gen(function* () {
      const { api, sent } = apiOf('github')
      assert.deepStrictEqual(yield* hostingOf('github').calls.reviewers(api, '/pulls/1', ['ada'], ['core']), {
        method: 'POST',
        path: '/pulls/1/requested_reviewers',
        body: { reviewers: ['ada'], team_reviewers: ['core'] },
      })
      assert.lengthOf(sent, 0)
      const lab = apiOf('gitlab')
      const refused = yield* Effect.flip(hostingOf('gitlab').calls.reviewers(lab.api, '/pulls/1', ['ada'], []))
      assert.strictEqual(refused._tag, 'CallRefused')
      assert.strictEqual(refused.message, 'GitLab reviewers are numeric user IDs; read /users with code_host_api to resolve names.')
      assert.lengthOf(lab.sent, 0)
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
    it.effect(`keep the reviewers ${fixture.product} has, as it replaces the list, and ask for each once`, () =>
      Effect.gen(function* () {
        const { api, sent } = apiOf(fixture.product, [['GET', 'https://api.host.test/pulls/1', { json: fixture.current }]])
        assert.deepStrictEqual(yield* hostingOf(fixture.product).calls.reviewers(api, '/pulls/1', fixture.asked, []), {
          method: 'PUT',
          path: '/pulls/1',
          body: fixture.expected,
        })
        assert.deepStrictEqual(
          sent.map((one) => `${one.method} ${one.url}`),
          ['GET https://api.host.test/pulls/1'],
        )
      }),
    )

  it.effect('resolve a thread on GitHub only where it is the change’s, and on the others by its id', () =>
    Effect.gen(function* () {
      const url = 'https://github.test/meridian/api/pull/7'
      const answering = (on: string) =>
        apiOf('github', [['POST', 'https://api.host.test/graphql', { json: { data: { node: { pullRequest: { url: on } } } } }]])
      const github = answering(url.toUpperCase())
      assert.deepStrictEqual(yield* hostingOf('github').calls.resolve(github.api, '/repos/meridian/api/pulls/7', url, 'PRRT_1', false), {
        query: 'mutation($id: ID!) { result: unresolveReviewThread(input: { threadId: $id }) { thread { id isResolved } } }',
        variables: { id: 'PRRT_1' },
      })
      const elsewhere = yield* Effect.flip(
        hostingOf('github').calls.resolve(answering('https://github.test/meridian/api/pull/8').api, '/pulls/7', url, 'PRRT_1', true),
      )
      assert.strictEqual(elsewhere._tag, 'CallRefused')
      const resolving = yield* hostingOf('github').calls.resolve(answering(url).api, '/repos/meridian/api/pulls/7', url, 'PRRT_1', true)
      assert.include(resolving.query, 'resolveReviewThread')
      assert.strictEqual(elsewhere.message, 'That review thread belongs to another pull request.')
      const none = apiOf('gitlab')
      assert.deepStrictEqual(yield* hostingOf('gitlab').calls.resolve(none.api, '/mr/7', url, 'a b', true), {
        method: 'PUT',
        path: '/mr/7/discussions/a%20b',
        body: { resolved: true },
      })
      assert.deepStrictEqual(yield* hostingOf('bitbucket_cloud').calls.resolve(none.api, '/pulls/1', url, '42', true), {
        method: 'POST',
        path: '/pulls/1/comments/42/resolve',
        body: {},
      })
      assert.deepStrictEqual(yield* hostingOf('bitbucket_cloud').calls.resolve(none.api, '/pulls/1', url, '42', false), {
        method: 'DELETE',
        path: '/pulls/1/comments/42/resolve',
        body: {},
      })
      assert.lengthOf(none.sent, 0)
      // Data Center's comment changes at the version it was read, and keeps its text.
      const dc = apiOf('bitbucket_dc', [['GET', 'https://api.host.test/pulls/1/comments/42', { json: { version: 4, text: 'Original' } }]])
      assert.deepStrictEqual(yield* hostingOf('bitbucket_dc').calls.resolve(dc.api, '/pulls/1', url, '42', true), {
        method: 'PUT',
        path: '/pulls/1/comments/42',
        body: { version: 4, state: 'RESOLVED' },
      })
      assert.deepStrictEqual((yield* hostingOf('bitbucket_dc').calls.resolve(dc.api, '/pulls/1', url, '42', false)).body, {
        version: 4,
        state: 'OPEN',
      })
    }),
  )

  it.effect('put a change back in draft as each host keeps one', () =>
    Effect.gen(function* () {
      const github = apiOf('github', [['GET', 'https://api.host.test/pulls/7', { json: { node_id: 'PR_7' } }]])
      assert.deepStrictEqual(yield* hostingOf('github').calls.draft(github.api, '/pulls/7', change('Retry')), {
        query: 'mutation($id: ID!) { result: convertPullRequestToDraft(input: { pullRequestId: $id }) { pullRequest { id isDraft } } }',
        variables: { id: 'PR_7' },
      })
      const none = apiOf('gitlab')
      assert.deepStrictEqual((yield* hostingOf('gitlab').calls.draft(none.api, '/mr/7', change('Retry'))).body, { title: 'Draft: Retry' })
      assert.deepStrictEqual((yield* hostingOf('gitlab').calls.draft(none.api, '/mr/7', change('draft: Retry'))).body, {
        title: 'draft: Retry',
      })
      assert.deepStrictEqual(yield* hostingOf('bitbucket_cloud').calls.draft(none.api, '/pulls/7', change('Retry')), {
        method: 'PUT',
        path: '/pulls/7',
        body: { draft: true },
      })
      const dc = apiOf('bitbucket_dc', [['GET', 'https://api.host.test/pulls/7', { json: { version: 3 } }]])
      assert.deepStrictEqual((yield* hostingOf('bitbucket_dc').calls.draft(dc.api, '/pulls/7', change('Retry'))).body, {
        version: 3,
        draft: true,
      })
    }),
  )

  it.effect('search GitHub within its thousand matches, and say when a search must be split', () =>
    Effect.gen(function* () {
      const search = hostingOf('github').calls.search!
      const { api, sent } = apiOf('github', [
        ['GET', /\/search\/issues/, { json: { total_count: 1500, incomplete_results: false, items: [{ number: 1 }] } }],
      ])
      assert.deepStrictEqual(yield* search(api, 'org:acme is:open', 9, 100), {
        total_count: 1500,
        incomplete_results: false,
        items: [{ number: 1 }],
        next_page: 10,
        window_exhausted: false,
        partition_required: true,
      })
      assert.strictEqual(
        sent[0]?.url,
        'https://api.host.test/search/issues?q=is%3Apr%20org%3Aacme%20is%3Aopen&sort=updated&order=desc&per_page=100&page=9',
      )
      assert.deepStrictEqual(yield* search(api, 'retry', 10, 100), {
        total_count: 1500,
        incomplete_results: false,
        items: [{ number: 1 }],
        next_page: null,
        window_exhausted: true,
        partition_required: true,
      })
      const past = yield* Effect.flip(search(api, 'retry', 11, 100))
      assert.strictEqual(past._tag, 'CallRefused')
      assert.include(past.message, 'at most 1000 matches')
      assert.lengthOf(sent, 2)
    }),
  )

  it.effect('search GitLab’s merge requests page by page', () =>
    Effect.gen(function* () {
      const { api, sent } = apiOf('gitlab', [
        ['GET', /&page=1&/, { json: [{ iid: 14 }], headers: { link: '<https://api.host.test/merge_requests?page=2>; rel="next"' } }],
        ['GET', /&page=2&/, { json: [{ iid: 15 }] }],
        ['GET', /&page=3&/, { json: [] }],
      ])
      const search = hostingOf('gitlab').calls.search!
      assert.deepStrictEqual(yield* search(api, 'retry', 1, 2), { items: [{ iid: 14 }], next_page: 2 })
      // A full page reads on, though the host gave no link.
      assert.deepStrictEqual(yield* search(api, 'retry', 2, 1), { items: [{ iid: 15 }], next_page: 3 })
      assert.deepStrictEqual(yield* search(api, 'retry', 3, 1), { items: [], next_page: null })
      assert.strictEqual(
        sent[0]?.url,
        'https://api.host.test/merge_requests?scope=all&state=all&search=retry&per_page=2&page=1&order_by=updated_at&sort=desc',
      )
    }),
  )

  it.effect('say an answer they can’t read is one, not something the agent asked wrongly', () =>
    Effect.gen(function* () {
      const { api } = apiOf('bitbucket_dc', [['GET', 'https://api.host.test/pulls/7', { json: { reviewers: 'none' } }]])
      const failed = yield* Effect.flip(hostingOf('bitbucket_dc').calls.reviewers(api, '/pulls/7', ['ada'], []))
      assert.strictEqual(failed._tag === 'ConnectorFailed' ? failed.reason : failed._tag, 'invalid_response')
      assert.strictEqual(failed.product, 'bitbucket_dc')
    }),
  )
})

describe('a tracker whose issues are a repository’s', () => {
  it('is GitHub or GitLab, and says the gaps its issues have in its own words', () => {
    assert.deepStrictEqual(
      Object.values(products)
        .filter((info) => trackerCapabilities(info.product)?.repositories === true)
        .map((info) => info.product),
      ['github', 'gitlab'],
    )
    assert.strictEqual(trackerCapabilities('trello')?.gaps?.project, 'a Trello card’s project is its board')
    assert.strictEqual(trackerCapabilities('jira_dc')?.gaps?.cycle, 'Jira’s sprints belong to its boards: Althar can’t set one yet')
    assert.isUndefined(trackerCapabilities('linear')?.gaps?.priority)
  })

  it.effect('has a comment read first where it is written to by its id alone, to be the issue’s', () =>
    Effect.gen(function* () {
      const issue = { id: 'I_1', ref: 'meridian/api#12' }
      const github = apiOf('github', [
        [
          'GET',
          'https://api.host.test/repos/meridian/api/issues/comments/5',
          { json: { issue_url: 'https://api.host.test/repos/Meridian/API/issues/12' } },
        ],
        [
          'GET',
          'https://api.host.test/repos/meridian/api/issues/comments/6',
          { json: { issue_url: 'https://api.host.test/repos/meridian/api/issues/13' } },
        ],
        ['GET', 'https://api.host.test/repos/meridian/api/issues/comments/7', { json: { issue_url: 'no address' } }],
      ])
      assert.isTrue(yield* commentOnIssue('github', github.api, issue, '5'))
      assert.isFalse(yield* commentOnIssue('github', github.api, issue, '6'))
      // Whose it is can't be read from an address that can't: it says so, and is neither.
      assert.strictEqual((yield* Effect.flip(commentOnIssue('github', github.api, issue, '7'))).reason, 'invalid_response')
      const linear = apiOf('linear', [
        [
          'POST',
          'https://api.host.test/graphql',
          ({ body }) => ({
            json: {
              data: {
                comment: { id: 'c', issue: { id: (body as { variables: { id: string } }).variables.id === 'mine' ? 'I_1' : 'I_2' } },
              },
            },
          }),
        ],
      ])
      assert.isTrue(yield* commentOnIssue('linear', linear.api, issue, 'mine'))
      assert.isFalse(yield* commentOnIssue('linear', linear.api, issue, 'theirs'))
      // A Jira comment is written to under its issue: nothing is read first.
      const jira = apiOf('jira_cloud')
      assert.isTrue(yield* commentOnIssue('jira_cloud', jira.api, { id: '1', ref: 'PAY-1' }, '9'))
      assert.lengthOf(jira.sent, 0)
    }),
  )
})
