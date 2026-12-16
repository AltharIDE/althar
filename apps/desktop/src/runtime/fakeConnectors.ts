import { existsSync, readFileSync } from 'node:fs'

import {
  type Access,
  type AccessLine,
  type AccessReport,
  ConnectorFailed,
  type Fetch,
  line,
  type MergeRules,
  type Product,
  type ProductInfo,
  products,
  pushAnswer,
} from '@althar/connectors'
import { type FakeCheck, makeFakeService, routed } from '@althar/connectors/testing'
import { Connectors } from '@althar/runtime'
import { Duration, Effect, Layer } from 'effect'

/*
 * A code host for the end-to-end tests: GitHub, answered by the connectors'
 * fake service in the runtime's own process, on an instance at
 * https://github.test, which no network reaches. Its repositories are
 * kestrel/api, with one issue, and kestrel/web where
 * ALTHAR_FAKE_REMOTE_WEB is set, with the pull requests ALTHAR_FAKE_PULLS
 * lists for a test to review, its token said to reach only some of the
 * account's where ALTHAR_FAKE_LIMITED is set; what is pushed to one goes to the bare
 * repository ALTHAR_FAKE_REMOTE_API or _WEB names, else ALTHAR_FAKE_REMOTE, and its commits have the checks
 * ALTHAR_FAKE_CHECKS names, where it does, passed once the file
 * ALTHAR_FAKE_CHECKS_PASS names is there, where it names one; a merge into
 * main requires what ALTHAR_FAKE_RULES says, where it does, and goes into its
 * merge queue where ALTHAR_FAKE_QUEUE is set; a call of a method
 * ALTHAR_FAKE_HELD names, as JSON, waits until the file it names for it is
 * there, which the test writes once it has seen what it looks for meanwhile:
 * at once unless it does; one of a method ALTHAR_FAKE_REFUSED names, as JSON,
 * is refused while the file it names for it is there, in the words the file holds. A pasted token connects it, and so
 * does gh's sign-in, which is signed in to it. Loaded only when
 * ALTHAR_FAKE_AGENTS is set, or, with real agents, ALTHAR_FAKE_CONNECTORS=github.
 */

export const HOST = 'https://github.test'

/** The checks every pull request's commits have, where a test names them (ALTHAR_FAKE_CHECKS, as JSON); else those a test sets. */
const namedChecks =
  process.env.ALTHAR_FAKE_CHECKS === undefined ? undefined : (JSON.parse(process.env.ALTHAR_FAKE_CHECKS) as ReadonlyArray<FakeCheck>)

/** The file once there the named checks have passed (ALTHAR_FAKE_CHECKS_PASS): as they run, until the test writes it. */
const passes = process.env.ALTHAR_FAKE_CHECKS_PASS

/** What a merge into main requires, where a test says (ALTHAR_FAKE_RULES, as JSON): its required checks, say. */
const rules = process.env.ALTHAR_FAKE_RULES === undefined ? undefined : (JSON.parse(process.env.ALTHAR_FAKE_RULES) as MergeRules)

/** The file each method's calls wait for, where a test holds them (ALTHAR_FAKE_HELD): as a host far away takes its time. */
const held = JSON.parse(process.env.ALTHAR_FAKE_HELD ?? '{}') as Readonly<Record<string, string>>

/** The file each method's calls are refused by, while a test keeps it (ALTHAR_FAKE_REFUSED): what it holds is the host's reason. */
const refusedBy = JSON.parse(process.env.ALTHAR_FAKE_REFUSED ?? '{}') as Readonly<Record<string, string>>

/** Until the test has written the file: read again every 20 ms, as a test's own waits are. */
const untilThere = (gate: string): Effect.Effect<void> =>
  Effect.suspend(() => (existsSync(gate) ? Effect.void : Effect.andThen(Effect.sleep(Duration.millis(20)), untilThere(gate))))

// A repository's pushes go to ALTHAR_FAKE_REMOTE_<NAME> where that is set, as a test of several repositories gives each its own.
const github = makeFakeService({
  webUrl: HOST,
  pushUrl: (path) => process.env[`ALTHAR_FAKE_REMOTE_${(path.at(-1) ?? '').toUpperCase()}`] ?? process.env.ALTHAR_FAKE_REMOTE ?? '',
  ...(namedChecks === undefined
    ? {}
    : {
        checksFor: () =>
          passes !== undefined && existsSync(passes) ? namedChecks.map((check) => ({ ...check, state: 'passed' as const })) : namedChecks,
      }),
  ...(rules === undefined ? {} : { rulesOf: () => rules }),
  waitsFor: (method) => {
    const gate = held[method]
    const refuses = refusedBy[method]
    return Effect.andThen(
      gate === undefined ? Effect.void : untilThere(gate),
      Effect.sync(() => {
        if (refuses !== undefined && existsSync(refuses))
          github.failNext(method, 'rejected', undefined, 405, { message: readFileSync(refuses, 'utf8') })
      }),
    )
  },
})
github.addRepository(['kestrel', 'api'])
if (process.env.ALTHAR_FAKE_QUEUE !== undefined) github.mergeQueue()
// Only for a test that gives it somewhere to push: every other sees the one repository it always did.
if (process.env.ALTHAR_FAKE_REMOTE_WEB !== undefined) github.addRepository(['kestrel', 'web'])
// A token made for some of the account's repositories, for a test that sees it said (ALTHAR_FAKE_LIMITED).
if (process.env.ALTHAR_FAKE_LIMITED !== undefined)
  github.limitReach({ by: 'token', url: `${HOST}/settings/personal-access-tokens`, owner: null })
// oxlint-disable-next-line althar/worded -- a fixture: what someone wrote on the code host
github.addIssue({ ref: 'kestrel/api#12', title: 'Checkout gives up after one try', body: 'It should retry.' })
// Pull requests someone else opened on kestrel/api, for a test that reviews them: each its title, author and head commit, which
// the test pushed to the remote as refs/pull/<n>/head, numbered from 1 in the order given.
for (const pull of JSON.parse(process.env.ALTHAR_FAKE_PULLS ?? '[]') as ReadonlyArray<{ title: string; author: string; headSha: string }>)
  github.addPullRequest({ path: ['kestrel', 'api'], ...pull })

/*
 * A company's own GitLab no one connected, for a test that names its address (ALTHAR_FAKE_GITLAB): it says what it is
 * without a sign-in, as a real one does at /api/v4/version, and a pasted token connects it. Its repository is fnt/engine,
 * pushed to ALTHAR_FAKE_REMOTE. A merge request someone opened on its own page is the one the file ALTHAR_FAKE_GITLAB_OPENED
 * names, as JSON (its source branch, title and head), from when the test writes it.
 */
const gitlabServer = process.env.ALTHAR_FAKE_GITLAB
const gitlab = makeFakeService({ product: 'gitlab', pushUrl: () => process.env.ALTHAR_FAKE_REMOTE ?? '' })
gitlab.addRepository(['fnt', 'engine'])
const openedOnPage = process.env.ALTHAR_FAKE_GITLAB_OPENED
let tookOpened = false
/** The merge request opened on GitLab's page, once the test has written it: taken once. */
const fromPage = () => {
  if (tookOpened || openedOnPage === undefined || !existsSync(openedOnPage)) return
  tookOpened = true
  const opened = JSON.parse(readFileSync(openedOnPage, 'utf8')) as { title: string; source: string; headSha: string }
  gitlab.addPullRequest({ path: ['fnt', 'engine'], author: 'you', target: 'main', ...opened })
}
const gitlabHost: typeof gitlab = {
  ...gitlab,
  findChange: (repository, source, from) => Effect.suspend(() => (fromPage(), gitlab.findChange(repository, source, from))),
  findChanges: (repository, source, from) => Effect.suspend(() => (fromPage(), gitlab.findChanges(repository, source, from))),
}

/** What answers at the company's GitLab without a sign-in: its version. Nothing else is reached. */
const answerWithout = (url: string): Promise<Response> =>
  gitlabServer !== undefined && url === `${gitlabServer}/api/v4/version`
    ? Promise.resolve(new Response(JSON.stringify({ version: '17.4.0', revision: 'e2e' }), { headers: { 'x-gitlab-meta': '{}' } }))
    : Promise.reject(new Error('The end-to-end tests reach no network'))

/**
 * Where a test pushes over HTTP to a server of its own on loopback (ALTHAR_FAKE_REMOTE), GitHub's check asks it git's first
 * question of a push, as the real check does, and says the repository it refuses: the only address these tests reach.
 */
const checkedPush: Access = (input) =>
  Effect.flatMap(github.access(input), (report): Effect.Effect<AccessReport> => {
    const remote = process.env.ALTHAR_FAKE_REMOTE ?? ''
    if (!/^http:\/\/127\.0\.0\.1:\d+\//.test(remote)) return Effect.succeed(report)
    return Effect.map(pushAnswer(globalThis.fetch, remote, 'Basic e2e'), (answer) =>
      answer !== 'no'
        ? report
        : {
            ...report,
            lines: report.lines.map((said) =>
              said.need === 'push'
                ? line('push', 'no', {
                    reason: { kind: 'no_push', names: ['kestrel/api'], url: 'https://github.com/settings/personal-access-tokens' },
                  })
                : said,
            ),
          },
    )
  })

export const fakeConnectors = Layer.succeed(
  Connectors,
  Connectors.of({
    products: [
      {
        ...products.github,
        hosted: { webUrl: HOST, apiUrl: `${HOST}/api/v3` },
        make: () => ({ host: github, tracker: github }),
        access: checkedPush,
      },
      ...(gitlabServer === undefined
        ? []
        : [{ ...products.gitlab, make: () => ({ host: gitlabHost, tracker: gitlabHost }), access: gitlab.access } satisfies ProductInfo]),
    ],
    fetch: answerWithout,
    clientIds: {},
    callbackPort: 0,
    // gh, signed in to the fake GitHub alone.
    cliToken: (tool, host) => Effect.succeed(tool === 'gh' && host === new URL(HOST).hostname ? 'gho_fake' : null),
  }),
)

/*
 * Every service, for seeing the walks in on a demo profile
 * (ALTHAR_FAKE_CONNECTORS=demo): each answered by a fake on its own hosted
 * address, which no network reaches, with the accounts of the people in
 * the design's world. gh is signed in to github.com and glab to
 * gitlab.com; a company's GitLab answers at git.halyard.dev, and Jira at
 * northwind.atlassian.net. Linear has two workspaces, Northwind and, for
 * a key with `halyard` in it, Halyard, side by side (ADR-059). A GitHub
 * token with `readonly` in it can't open pull requests the first time it is
 * checked; an Atlassian token with `old` in it ran out. Given
 * ALTHAR_TRELLO_CLIENT_ID, Trello signs in through Althar's app in the
 * browser, whose page comes back to the loopback address as Atlassian's would.
 */

const fake = (
  product: Product,
  login: string,
  repositories: ReadonlyArray<ReadonlyArray<string>> = [],
  workspace?: { readonly key: string; readonly name: string },
) => {
  const service = makeFakeService({
    product,
    account: {
      id: workspace === undefined ? login : `${login}@${workspace.key}`,
      login,
      name: null,
      ...(workspace === undefined ? {} : { workspace }),
    },
  })
  for (const path of repositories) service.addRepository(path)
  return service
}

const demo = {
  github: fake('github', 'balazs', [
    ['northwind', 'kestrel-api'],
    ['northwind', 'kestrel-web'],
  ]),
  gitlab: fake('gitlab', 'balazs.k', [['halyard', 'gateway']]),
  bitbucket_cloud: fake('bitbucket_cloud', 'balazs@tessera.studio', [['tessera-studio', 'tessera-app']]),
  bitbucket_dc: fake('bitbucket_dc', 'balazs'),
  linear: fake('linear', 'balazs', [], { key: 'northwind', name: 'Northwind' }),
  jira_cloud: fake('jira_cloud', 'balazs@northwind.io'),
  jira_dc: fake('jira_dc', 'balazs'),
  trello: fake('trello', 'balazsk'),
  clickup: fake('clickup', 'balazs'),
} satisfies Record<Product, ReturnType<typeof makeFakeService>>

/** Linear's other workspace, which a key with `halyard` in it signs in to. */
const halyard = fake('linear', 'balazs', [], { key: 'halyard', name: 'Halyard' })

/** The fake a token signs in to: Linear's by its workspace, every other product's own. */
const serviceFor = (product: Product, token: string) => (product === 'linear' && token.includes('halyard') ? halyard : demo[product])

/* Tokens checked once, so a token changed on its page reads as changed when checked again. */
const checked = new Set<string>()

/** A product's check, as its service would answer on the demo's world. */
const demoAccess =
  (product: Product): Access =>
  (input) =>
    Effect.map(serviceFor(product, input.credential.token).access(input), (report): AccessReport => {
      const token = input.credential.token
      const first = !checked.has(token)
      checked.add(token)
      const host = new URL(input.webUrl).host
      const lines: Array<AccessLine> = []
      if (!input.hosted && (product === 'gitlab' || product === 'bitbucket_dc')) lines.push(line('server', 'ok', { fact: host }))
      if (product === 'jira_cloud' || product === 'jira_dc') lines.push(line('site', 'ok', { fact: host }))
      if (product === 'trello' && input.credential.kind === 'app')
        lines.push(line('key', 'ok', { fact: `····${input.credential.key.slice(-4)}` }))
      for (const said of report.lines) {
        if (said.need === 'reach' && said.state === 'ok')
          lines.push({ ...said, fact: product === 'gitlab' ? 'Developer' : product === 'bitbucket_cloud' ? 'write' : said.fact })
        else if (said.need === 'read') lines.push({ ...said, count: product === 'trello' ? 4 : product === 'linear' ? 3 : 6 })
        else if (said.need === 'changes' && product === 'github' && token.includes('readonly') && first)
          lines.push(
            line('changes', 'no', {
              reason: { kind: 'permission', permission: 'Pull requests', url: 'https://github.com/settings/personal-access-tokens' },
            }),
          )
        else lines.push(said)
      }
      const expiresAt =
        product === 'github' && input.auth === 'token' && token.startsWith('github_pat_')
          ? '2027-01-08T00:00:00.000Z'
          : product === 'gitlab'
            ? '2026-12-31T00:00:00.000Z'
            : null
      // gh's sign-in is an OAuth token, which says its scopes.
      const scopes = token === 'gho_demo' ? ['repo', 'workflow', 'read:org', 'gist'] : report.scopes
      return { ...report, lines, expiresAt, scopes }
    })

/** A fake's adapter, refusing an Atlassian token that ran out. */
const demoMake =
  (product: Product): NonNullable<ProductInfo['make']> =>
  (options) => {
    const service = demo[product]
    const account = Effect.flatMap(options.credential, (credential) =>
      credential.token.includes('old')
        ? // oxlint-disable-next-line althar/worded -- a fixture: the code host’s own refusal
          Effect.fail(new ConnectorFailed({ product, reason: 'unauthorized', status: 401, message: 'Unauthorized' }))
        : serviceFor(product, credential.token).account,
    )
    // Linear's two workspaces, each through the token that signs in to it.
    if (product === 'linear') return { tracker: { ...routed((token) => serviceFor(product, token)).tracker(options), account } }
    const adapter = { ...service, account }
    return products[product].host ? { host: adapter, ...(products[product].tracker ? { tracker: adapter } : {}) } : { tracker: adapter }
  }

/** What the demo's servers answer, asked without signing in. */
const demoFetch: Fetch = async (url) => {
  // Atlassian's token endpoint, for Trello's sign-in through Althar's app: a token for every scope it asks, renewed for an hour.
  if (url === 'https://auth.atlassian.com/oauth/token')
    return new Response(
      JSON.stringify({
        access_token: 'trello-oauth-demo',
        refresh_token: 'trello-refresh-demo',
        expires_in: 3_600,
        scope: 'read:board:trello write:board:trello read:member:trello offline_access',
      }),
      { status: 200 },
    )
  if (url === 'https://git.halyard.dev/api/v4/version')
    return new Response(JSON.stringify({ message: '401 Unauthorized' }), { status: 401, headers: { 'x-gitlab-meta': '{}' } })
  if (url === 'https://northwind.atlassian.net/rest/api/2/serverInfo')
    return new Response(
      JSON.stringify({
        deploymentType: 'Cloud',
        baseUrl: 'https://northwind.atlassian.net',
        version: '1001.0.0',
        versionNumbers: [1001, 0, 0],
      }),
      { status: 200 },
    )
  throw new Error('The demo reaches no network')
}

export const demoConnectors = Layer.succeed(
  Connectors,
  Connectors.of({
    products: Object.values(products).map((info) => ({ ...info, make: demoMake(info.product), access: demoAccess(info.product) })),
    fetch: demoFetch,
    // Trello's sign-in through Althar's app where the run gives its id, as a build given one does; every other service's by a token.
    clientIds: process.env.ALTHAR_TRELLO_CLIENT_ID ? { trello: process.env.ALTHAR_TRELLO_CLIENT_ID } : {},
    callbackPort: 0,
    cliToken: (tool, host) =>
      Effect.succeed(tool === 'gh' && host === 'github.com' ? 'gho_demo' : tool === 'glab' && host === 'gitlab.com' ? 'glpat-demo' : null),
  }),
)
