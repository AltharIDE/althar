import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { ConnectorFailed } from '../../src/http/errors'
import type { ChangeRequest, Repository } from '../../src/model/model'
import { makeBitbucketCloud, makeGitHub, makeGitLab } from '../held'
import { type Answer, type Route, stubFetch } from '../stub'

/*
 * What a host did, read back at once, where that read fails: the host did it all the same, so whatever the read was
 * answered, a rate limit or a sign-in that ran out, it is never the host's refusal of what was asked. Its answer is lost,
 * and whoever asked reads it back before asking again.
 */

const HEAD = '6dcb09b5b57875f334f61aebed695e2e4193db5e'
const credential = Effect.succeed({ kind: 'bearer', token: 'made-up-for-a-test' } as const)

/** How a read is turned down though the account may read it: over its limit, its sign-in out, and kept out of it. */
const TURNED_DOWN: ReadonlyArray<Answer> = [
  { status: 429, headers: { 'retry-after': '60' }, json: { message: 'Slow down' } },
  { status: 401, json: { message: 'Signed out' } },
  { status: 403, json: { message: 'Forbidden' } },
  { status: 404, json: { message: 'Not found' } },
]

/** Answers as `first` until what was asked is done, and then turns it down. */
const after = (done: () => boolean, first: Answer, then: Answer) => () => (done() ? then : first)

const lost = (failed: ConnectorFailed) => {
  assert.strictEqual(failed.reason, 'unreachable', failed.message)
  assert.isUndefined(failed.undone)
}

const repository = (webUrl: string, path: ReadonlyArray<string>): Repository => ({
  id: '7',
  path,
  defaultBranch: 'main',
  webUrl,
  canPush: true,
  merges: ['merge'],
})

const change = (url: string): ChangeRequest => ({
  id: '12',
  number: 12,
  title: 'Round the amounts',
  body: '',
  url,
  state: 'open',
  draft: false,
  source: 'rounding',
  target: 'main',
  headSha: HEAD,
  author: null,
  additions: null,
  deletions: null,
  changedFiles: null,
  updatedAt: '',
})

const gate = (kind: 'deployment' | 'environment' | 'manual_job') => ({ id: '41', name: 'release', kind, approvable: true, url: null })
const run = { id: '47', name: 'Release', ref: 'v1.0.0', sha: HEAD, state: 'queued', url: null, gates: [] } as const

describe('on GitLab', () => {
  const API = 'https://gitlab.com/api/v4/projects/7'
  const gitlab = (routes: ReadonlyArray<Route>) =>
    makeGitLab({ fetch: stubFetch(routes).fetch, apiUrl: 'https://gitlab.com/api/v4', webUrl: 'https://gitlab.com', credential })
  const repo = repository('https://gitlab.com/kestrel/api', ['kestrel', 'api'])

  it.effect('a merge train took it', () =>
    Effect.gen(function* () {
      for (const answer of TURNED_DOWN) {
        const host = gitlab([
          ['POST', `${API}/merge_trains/merge_requests/12`, { status: 201, json: [{ id: 1 }] }],
          ['GET', `${API}/merge_requests/12`, answer],
        ])
        lost(yield* Effect.flip(host.enqueue(repo, change('https://gitlab.com/kestrel/api/-/merge_requests/12'))))
      }
    }),
  )

  it.effect('a deployment was approved, and a job played', () =>
    Effect.gen(function* () {
      for (const answer of TURNED_DOWN)
        for (const kind of ['deployment', 'manual_job'] as const) {
          const host = gitlab([
            ['POST', `${API}/deployments/41/approval`, { json: { status: 'approved' } }],
            ['POST', `${API}/jobs/41/play`, { json: { id: 41 } }],
            ['GET', `${API}/pipelines/47`, answer],
          ])
          lost(yield* Effect.flip(host.approveRun(repo, run, gate(kind))))
        }
    }),
  )
})

describe('on GitHub', () => {
  const API = 'https://api.github.com/repos/kestrel/api'
  const github = (routes: ReadonlyArray<Route>) =>
    makeGitHub({ fetch: stubFetch(routes).fetch, apiUrl: 'https://api.github.com', webUrl: 'https://github.com', credential })
  const repo = repository('https://github.com/kestrel/api', ['kestrel', 'api'])

  it.effect('an environment was approved, and what its run still waits on is read after it', () =>
    Effect.gen(function* () {
      const going = { id: 47, name: 'Release', head_branch: 'v1.0.0', head_sha: HEAD, status: 'waiting', conclusion: null }
      for (const answer of TURNED_DOWN) {
        const host = github([
          ['POST', `${API}/actions/runs/47/pending_deployments`, { json: [] }],
          ['GET', `${API}/actions/runs/47`, answer],
        ])
        lost(yield* Effect.flip(host.approveRun(repo, run, gate('environment'))))
        const waiting = github([
          ['POST', `${API}/actions/runs/47/pending_deployments`, { json: [] }],
          ['GET', `${API}/actions/runs/47`, { json: going }],
          ['GET', `${API}/actions/runs/47/pending_deployments`, answer],
        ])
        lost(yield* Effect.flip(waiting.approveRun(repo, run, gate('environment'))))
      }
    }),
  )
})

describe('on Bitbucket Cloud', () => {
  const API = 'https://api.bitbucket.org/2.0/repositories/kestrel/api'
  const URL = 'https://bitbucket.org/kestrel/api/pull-requests/12'
  const repo = repository('https://bitbucket.org/kestrel/api', ['kestrel', 'api'])
  const full_name = 'kestrel/api'
  const pull = {
    id: 12,
    title: 'Round the amounts',
    description: '',
    state: 'OPEN',
    draft: false,
    source: { branch: { name: 'rounding' }, commit: { hash: HEAD.slice(0, 12) }, repository: { full_name } },
    destination: { branch: { name: 'main' }, commit: { hash: 'd00fcf783635' }, repository: { full_name } },
    author: null,
    links: { html: { href: URL } },
    created_on: '2026-10-07T07:23:15.940561+00:00',
    updated_on: '2026-10-07T07:42:42.339018+00:00',
  }
  const cloud = (routes: ReadonlyArray<Route>) =>
    makeBitbucketCloud({
      fetch: stubFetch(routes).fetch,
      apiUrl: 'https://api.bitbucket.org/2.0',
      webUrl: 'https://bitbucket.org',
      credential,
    })
  /** A pull request that merges, `answer` to whoever reads it after. */
  const merging = (answer: Answer): ReadonlyArray<Route> => {
    let merged = false
    return [
      ['GET', `${API}/pullrequests/12`, after(() => merged, { json: pull }, answer)],
      ['GET', `${API}/refs/branches/main`, { json: { name: 'main', merge_strategies: ['merge_commit'] } }],
      [
        'POST',
        `${API}/pullrequests/12/merge`,
        () => {
          merged = true
          return { status: 202, json: {} }
        },
      ],
      ['GET', `${API}/merge-queues?target_branch=main`, { json: { values: [{ uuid: '{q}', state: 'ACTIVE' }] } }],
    ]
  }

  it.effect('a pull request merged', () =>
    Effect.gen(function* () {
      for (const answer of TURNED_DOWN) lost(yield* Effect.flip(cloud(merging(answer)).merge(repo, change(URL))))
    }),
  )

  it.effect('a merge queue took it', () =>
    Effect.gen(function* () {
      for (const answer of TURNED_DOWN) {
        lost(yield* Effect.flip(cloud(merging(answer)).enqueue(repo, change(URL))))
        // Read as it stands, with whether it is in the queue turned down; one the queue hasn't isn't in it.
        const asked = cloud([['GET', `${API}/merge-queues/%7Bq%7D/queue/12`, answer], ...merging({ json: pull })]).enqueue(
          repo,
          change(URL),
        )
        if (answer.status === 404) assert.isFalse((yield* asked).queued)
        else lost(yield* Effect.flip(asked))
      }
    }),
  )

  it.effect('a file is in Downloads', () =>
    Effect.gen(function* () {
      for (const answer of TURNED_DOWN) {
        let put = false
        const host = cloud([
          ['GET', `${API}/downloads?pagelen=100`, after(() => put, { json: { values: [] } }, answer)],
          ['GET', `${API}/refs/tags/v1.0.0`, { json: { name: 'v1.0.0', target: { hash: HEAD } } }],
          [
            'POST',
            `${API}/downloads`,
            () => {
              put = true
              return { status: 201 }
            },
          ],
        ])
        const files = [{ name: 'app.zip', bytes: new Uint8Array([1, 2, 3]), mediaType: 'application/zip' }]
        lost(yield* Effect.flip(host.publishRelease(repo, 'v1.0.0', { files })))
      }
    }),
  )
})
