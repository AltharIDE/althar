import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { Repository } from '../../src/model/model'
import { type Route, stubFetch } from '../stub'
import { makeBitbucketCloud, makeBitbucketDataCenter, makeGitHub, makeGitLab } from '../held'

/*
 * Releases on each host's own API (ADR-081, "A release"): what each adapter
 * asks, and what it makes of the answers. The answers follow the examples of
 * each host's REST reference, trimmed: GitHub's refs, releases and workflow
 * runs; GitLab's tags, releases, pipelines, jobs and deployments; Bitbucket
 * Cloud's refs, Downloads and pipelines; Data Center's tags and builds.
 */

const HEAD = '6dcb09b5b57875f334f61aebed695e2e4193db5e'
const OTHER = '7638417db6d59f3c431d3e1f261cc637155684cd'

const repository = (webUrl: string, path: ReadonlyArray<string> = ['octocat', 'hello']): Repository => ({
  id: '1296269',
  path,
  defaultBranch: 'main',
  webUrl,
  canPush: true,
  merges: ['merge'],
})

describe('GitHub’s releases', () => {
  const API = 'https://api.github.com/repos/octocat/hello'
  const repo = repository('https://github.com/octocat/hello')
  const github = (routes: ReadonlyArray<Route>) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: makeGitHub({
        fetch,
        apiUrl: 'https://api.github.com',
        webUrl: 'https://github.com',
        credential: Effect.succeed({ kind: 'bearer', token: 'ghu_t' }),
      }),
      sent,
    }
  }

  it.effect('makes a tag as a ref, peels an annotated one, refuses one taken, and moves it only when asked', () =>
    Effect.gen(function* () {
      let at: string | null = null
      const { host, sent } = github([
        ['GET', `${API}/commits/main`, { json: { sha: HEAD } }],
        [
          'GET',
          `${API}/git/ref/tags/v0.7.0`,
          () => (at === null ? { status: 404, json: { message: 'Not Found' } } : { json: { object: { sha: at, type: 'commit' } } }),
        ],
        [
          'POST',
          `${API}/git/refs`,
          (request) => {
            at = (request.body as { sha: string }).sha
            return { status: 201, json: { ref: 'refs/tags/v0.7.0' } }
          },
        ],
        ['PATCH', `${API}/git/refs/tags/v0.7.0`, { json: {} }],
        ['GET', `${API}/git/ref/tags/v0.6.1`, { json: { object: { sha: 'aaa', type: 'tag' } } }],
        ['GET', `${API}/git/tags/aaa`, { json: { object: { sha: OTHER, type: 'commit' } } }],
      ])
      assert.strictEqual(host.releasing, 'draft')
      const head = yield* host.commitOf(repo, 'main')
      assert.isNull(yield* host.tag(repo, 'v0.7.0'))
      assert.deepStrictEqual(yield* host.pushTag(repo, { name: 'v0.7.0', commit: head }), {
        name: 'v0.7.0',
        commit: HEAD,
        url: 'https://github.com/octocat/hello/releases/tag/v0.7.0',
      })
      assert.deepStrictEqual(sent.find((one) => one.method === 'POST')?.body, { ref: 'refs/tags/v0.7.0', sha: HEAD })
      // There already, on the same commit: nothing is sent.
      yield* host.pushTag(repo, { name: 'v0.7.0', commit: HEAD })
      assert.lengthOf(
        sent.filter((one) => one.method === 'POST'),
        1,
      )
      const taken = yield* Effect.flip(host.pushTag(repo, { name: 'v0.7.0', commit: OTHER }))
      assert.match(taken.message, /^v0\.7\.0 is on 6dcb09b5 already\. Moving a tag must be asked for/)
      assert.isUndefined(sent.find((one) => one.method === 'PATCH'))
      yield* host.pushTag(repo, { name: 'v0.7.0', commit: OTHER, move: true })
      assert.deepStrictEqual(sent.find((one) => one.method === 'PATCH')?.body, { sha: OTHER, force: true })
      // An annotated tag is a tag object, peeled to its commit.
      assert.strictEqual((yield* host.tag(repo, 'v0.6.1'))?.commit, OTHER)
    }),
  )

  it.effect('finds a draft only in the list, publishes it by turning its draft off, and leaves one out already', () =>
    Effect.gen(function* () {
      let draft = true
      const release = () => ({
        id: 1,
        tag_name: 'v0.7.0',
        name: 'Althar 0.7.0',
        draft,
        html_url: 'https://github.com/octocat/hello/releases/tag/v0.7.0',
        assets: [{ name: 'Althar-0.7.0-arm64.dmg', size: 1024, browser_download_url: 'https://github.com/a.dmg' }],
      })
      const { host, sent } = github([
        ['GET', `${API}/releases?per_page=100`, () => ({ json: [{ ...release(), id: 2, tag_name: 'v0.6.1', draft: false }, release()] })],
        [
          'PATCH',
          `${API}/releases/1`,
          () => {
            draft = false
            return { json: release() }
          },
        ],
      ])
      assert.deepInclude(yield* host.release(repo, 'v0.7.0'), { state: 'draft', name: 'Althar 0.7.0' })
      const out = yield* host.publishRelease(repo, 'v0.7.0', {})
      assert.deepInclude(out, { state: 'published', id: '1' })
      assert.deepStrictEqual(out.files, [{ name: 'Althar-0.7.0-arm64.dmg', size: 1024, url: 'https://github.com/a.dmg' }])
      assert.deepStrictEqual(sent.find((one) => one.method === 'PATCH')?.body, { draft: false })
      yield* host.publishRelease(repo, 'v0.7.0', {})
      assert.lengthOf(
        sent.filter((one) => one.method === 'PATCH'),
        1,
      )
      assert.strictEqual((yield* Effect.flip(host.publishRelease(repo, 'v0.8.0', {}))).reason, 'not_found')
    }),
  )

  it.effect('reads a tag’s runs with the environments they wait on, approves one, refuses with its button, and reruns failed jobs', () =>
    Effect.gen(function* () {
      const run = {
        id: 30433642,
        name: 'release',
        head_branch: 'v0.7.0',
        head_sha: HEAD,
        status: 'waiting',
        conclusion: null,
        html_url: 'https://github.com/octocat/hello/actions/runs/30433642',
      }
      const { host, sent } = github([
        [
          'GET',
          `${API}/actions/runs?branch=v0.7.0&per_page=20`,
          {
            json: {
              workflow_runs: [run, { ...run, id: 1, head_branch: 'main' }, { ...run, id: 2, status: 'completed', conclusion: 'failure' }],
            },
          },
        ],
        [
          'GET',
          `${API}/actions/runs/30433642/pending_deployments`,
          {
            json: [
              { environment: { id: 161088068, name: 'release' }, current_user_can_approve: true },
              { environment: { id: 161088069, name: 'production' }, current_user_can_approve: false },
            ],
          },
        ],
        ['POST', `${API}/actions/runs/30433642/pending_deployments`, { json: [] }],
        ['GET', `${API}/actions/runs/30433642`, { json: { ...run, status: 'in_progress' } }],
        ['POST', `${API}/actions/runs/2/rerun-failed-jobs`, { status: 201, json: {} }],
      ])
      const runs = yield* host.runs(repo, 'v0.7.0')
      assert.deepStrictEqual(
        runs.map((one) => [one.id, one.state]),
        [
          ['30433642', 'queued'],
          ['2', 'failed'],
        ],
      )
      const [waiting, failed] = runs
      assert.deepStrictEqual(
        waiting?.gates.map((gate) => [gate.id, gate.name, gate.kind, gate.approvable]),
        [
          ['161088068', 'release', 'environment', true],
          ['161088069', 'production', 'environment', false],
        ],
      )
      const refused = yield* Effect.flip(host.approveRun(repo, waiting!, waiting!.gates[1]!))
      assert.strictEqual(refused.reason, 'forbidden')
      assert.include(refused.message, 'https://github.com/octocat/hello/actions/runs/30433642')
      const { host: rejected } = github([
        ['POST', `${API}/actions/runs/30433642/pending_deployments`, { status: 422, json: { message: 'Validation Failed' } }],
      ])
      const validation = yield* Effect.flip(rejected.approveRun(repo, waiting!, { ...waiting!.gates[0]!, url: null }))
      assert.strictEqual(validation.reason, 'forbidden')
      assert.notInclude(validation.message, 'Its button')
      const after = yield* host.approveRun(repo, waiting!, waiting!.gates[0]!)
      assert.strictEqual(after.state, 'running')
      assert.deepInclude(sent.find((one) => one.method === 'POST')?.body as object, { environment_ids: [161088068], state: 'approved' })
      assert.isTrue(yield* host.rerunFailed(repo, failed!))
    }),
  )

  it.effect('distinguishes completed workflow outcomes and supplies a name for a queued run without metadata', () =>
    Effect.gen(function* () {
      const tag = 'v0.7.0'
      const conclusions = ['success', 'skipped', 'cancelled', 'neutral', 'timed_out']
      const { host, sent } = github([
        [
          'GET',
          `${API}/actions/runs?branch=${tag}&per_page=20`,
          {
            json: {
              workflow_runs: [
                ...conclusions.map((conclusion, id) => ({ id, head_branch: tag, status: 'completed', conclusion })),
                { id: 5, head_branch: tag },
              ],
            },
          },
        ],
      ])
      const runs = yield* host.runs(repo, tag)
      assert.deepStrictEqual(
        runs.map((run) => run.state),
        ['passed', 'skipped', 'cancelled', 'neutral', 'failed', 'queued'],
      )
      assert.deepStrictEqual(runs.at(-1), { id: '5', name: 'Run 5', ref: tag, sha: null, state: 'queued', url: null, gates: [] })
      assert.lengthOf(sent, 1)
    }),
  )

  it.effect('rereads an ambiguous tag deletion and propagates the rejection if the ref still exists', () =>
    Effect.gen(function* () {
      const tag = 'v0.7.0'
      for (const present of [false, true]) {
        const { host, sent } = github([
          ['DELETE', `${API}/git/refs/tags/${tag}`, { status: 422, json: { message: 'Reference cannot be deleted' } }],
          [
            'GET',
            `${API}/git/ref/tags/${tag}`,
            present ? { json: { object: { sha: HEAD, type: 'commit' } } } : { status: 404, json: { message: 'Not Found' } },
          ],
        ])
        const result = yield* Effect.result(host.deleteTag(repo, tag))
        assert.strictEqual(result._tag, present ? 'Failure' : 'Success')
        if (result._tag === 'Failure') assert.include(result.failure.message, 'Reference cannot be deleted')
        assert.deepStrictEqual(
          sent.map(({ method }) => method),
          ['DELETE', 'GET'],
        )
      }
    }),
  )

  it.effect('rereads a ref created concurrently without silently accepting a differing commit', () =>
    Effect.gen(function* () {
      const tag = 'v0.7.0'
      for (const commit of [HEAD, OTHER, null]) {
        let reads = 0
        const { host, sent } = github([
          [
            'GET',
            `${API}/git/ref/tags/${tag}`,
            () =>
              reads++ === 0 || commit === null
                ? { status: 404, json: { message: 'Not Found' } }
                : { json: { object: { sha: commit, type: 'commit' } } },
          ],
          ['POST', `${API}/git/refs`, { status: 422, json: { message: 'Reference already exists' } }],
        ])
        const result = yield* Effect.result(host.pushTag(repo, { name: tag, commit: HEAD }))
        assert.strictEqual(result._tag, commit === HEAD ? 'Success' : 'Failure')
        if (result._tag === 'Success') assert.strictEqual(result.success.commit, HEAD)
        else assert.include(result.failure.message, commit === null ? 'Reference already exists' : commit.slice(0, 8))
        assert.deepStrictEqual(
          sent.map(({ method }) => method),
          ['GET', 'POST', 'GET'],
        )
      }
    }),
  )

  it.effect('reads a release and a run with little said of them, and publishes one with only what was given', () =>
    Effect.gen(function* () {
      const draft = { id: 9, tag_name: 'v0.8.0', draft: true }
      const { host, sent } = github([
        [
          'GET',
          `${API}/releases?per_page=100`,
          { json: [{ id: 8, tag_name: 'v0.7.0', draft: false, assets: [{ name: 'a.zip' }] }, draft] },
        ],
        ['PATCH', `${API}/releases/9`, { json: { ...draft, draft: false, name: 'Eight' } }],
        [
          'GET',
          /\/actions\/runs\?/,
          {
            json: {
              workflow_runs: [
                { id: 5, head_branch: 'v0.8.0', status: 'waiting' },
                { id: 6, status: 'in_progress' },
              ],
            },
          },
        ],
        ['GET', `${API}/actions/runs/5/pending_deployments`, { json: [{ environment: { id: 1, name: 'live' } }] }],
      ])
      assert.deepStrictEqual(yield* host.release(repo, 'v0.7.0'), {
        id: '8',
        tag: 'v0.7.0',
        name: null,
        state: 'published',
        url: null,
        files: [{ name: 'a.zip', size: null, url: null }],
      })
      assert.isNull(yield* host.release(repo, 'v9'))
      yield* host.publishRelease(repo, 'v0.8.0', { name: 'Eight', notes: 'What is new' })
      assert.deepInclude(sent.at(-1)?.body as object, { name: 'Eight', body: 'What is new' })
      yield* host.publishRelease(repo, 'v0.8.0', {})
      assert.notProperty(sent.at(-1)?.body as object, 'name')
      const [waiting] = yield* host.runs(repo, 'v0.8.0')
      assert.deepInclude(waiting, { name: 'Run 5', ref: 'v0.8.0', sha: null, url: null })
      assert.deepStrictEqual(waiting?.gates, [{ id: '1', name: 'live', kind: 'environment', approvable: false, url: null }])
      const refused = yield* Effect.flip(host.approveRun(repo, waiting!, waiting!.gates[0]!))
      assert.notInclude(refused.message, 'Its button')
    }),
  )
})

describe('GitLab’s releases', () => {
  const API = 'https://gitlab.com/api/v4/projects/1296269'
  const repo = repository('https://gitlab.com/octocat/hello')
  const gitlab = (routes: ReadonlyArray<Route>) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: makeGitLab({
        fetch,
        apiUrl: 'https://gitlab.com/api/v4',
        webUrl: 'https://gitlab.com',
        credential: Effect.succeed({ kind: 'bearer', token: 'glpat-t' }),
      }),
      sent,
    }
  }

  it.effect('moves a tag by deleting and making it again, and makes the release, which is publishing it', () =>
    Effect.gen(function* () {
      let at: string | null = HEAD
      let released = false
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/repository/tags/v0.7.0`,
          () => (at === null ? { status: 404, json: { message: '404 Tag Not Found' } } : { json: { name: 'v0.7.0', commit: { id: at } } }),
        ],
        [
          'DELETE',
          `${API}/repository/tags/v0.7.0`,
          () => {
            at = null
            return { status: 204 }
          },
        ],
        [
          'POST',
          `${API}/repository/tags`,
          (request) => {
            at = (request.body as { ref: string }).ref
            return { status: 201, json: { name: 'v0.7.0', commit: { id: at } } }
          },
        ],
        [
          'GET',
          `${API}/releases/v0.7.0`,
          () => (released ? { json: { tag_name: 'v0.7.0', name: 'Althar 0.7.0' } } : { status: 404, json: { message: '404 Not Found' } }),
        ],
        [
          'POST',
          `${API}/releases`,
          () => {
            released = true
            return { status: 201, json: { tag_name: 'v0.7.0', name: 'Althar 0.7.0', _links: { self: 'https://gitlab.com/r' } } }
          },
        ],
      ])
      assert.strictEqual(host.releasing, 'made')
      assert.include((yield* Effect.flip(host.pushTag(repo, { name: 'v0.7.0', commit: OTHER }))).message, 'Moving a tag must be asked for')
      const moved = yield* host.pushTag(repo, { name: 'v0.7.0', commit: OTHER, move: true })
      assert.strictEqual(moved.commit, OTHER)
      assert.deepStrictEqual(
        sent.filter((one) => one.method !== 'GET').map((one) => one.method),
        ['DELETE', 'POST'],
      )
      assert.isNull(yield* host.release(repo, 'v0.7.0'))
      const made = yield* host.publishRelease(repo, 'v0.7.0', { name: 'Althar 0.7.0', notes: 'New: releases.' })
      assert.deepInclude(made, { state: 'published', url: 'https://gitlab.com/r' })
      assert.deepStrictEqual(sent.at(-1)?.body, { tag_name: 'v0.7.0', name: 'Althar 0.7.0', description: 'New: releases.' })
      yield* host.publishRelease(repo, 'v0.7.0', {})
      assert.lengthOf(
        sent.filter((one) => one.url === `${API}/releases` && one.method === 'POST'),
        1,
      )
    }),
  )

  it.effect('accepts a tag another request created at the same commit, and refuses one left on a different commit', () =>
    Effect.gen(function* () {
      const race = (commit: string | null) =>
        gitlab([
          [
            'GET',
            `${API}/repository/tags/v0.7.0`,
            () =>
              commit === null
                ? { status: 404, json: { message: '404 Tag Not Found' } }
                : { json: { name: 'v0.7.0', commit: { id: commit } } },
          ],
          ['POST', `${API}/repository/tags`, { status: 400, json: { message: 'Tag already exists' } }],
        ]).host
      const kept = yield* race(OTHER).pushTag(repo, { name: 'v0.7.0', commit: OTHER })
      assert.strictEqual(kept.commit, OTHER)
      const taken = yield* Effect.flip(race(HEAD).pushTag(repo, { name: 'v0.7.0', commit: OTHER }))
      assert.include(taken.message, 'Moving a tag must be asked for')
      const gone = yield* Effect.flip(race(null).pushTag(repo, { name: 'v0.7.0', commit: OTHER }))
      assert.include(gone.message, 'already exists')
      // Deleting a tag that is already gone is the same as deleting it.
      yield* race(null).deleteTag(repo, 'v0.7.0')
    }),
  )

  it.effect('waits on a blocked deployment and a manual job; approves the one, plays the other, and says when GitLab refuses', () =>
    Effect.gen(function* () {
      let refuse = true
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/pipelines?ref=v0.7.0&order_by=id&sort=desc&per_page=20`,
          { json: [{ id: 47, ref: 'v0.7.0', sha: HEAD, status: 'manual', web_url: 'https://gitlab.com/p/47' }] },
        ],
        [
          'GET',
          `${API}/pipelines/47/jobs?scope[]=manual`,
          {
            json: [
              { id: 7, name: 'deploy', web_url: 'https://gitlab.com/j/7' },
              { id: 8, name: 'publish', web_url: 'https://gitlab.com/j/8' },
            ],
          },
        ],
        [
          'GET',
          `${API}/deployments?status=blocked&order_by=updated_at&sort=desc&per_page=50`,
          { json: [{ id: 41, environment: { name: 'production' }, deployable: { id: 7 } }] },
        ],
        [
          'POST',
          `${API}/deployments/41/approval`,
          () => (refuse ? { status: 403, json: { message: '403 Forbidden' } } : { json: { status: 'approved' } }),
        ],
        ['POST', `${API}/jobs/8/play`, { json: { id: 8 } }],
        ['GET', `${API}/pipelines/47`, { json: { id: 47, ref: 'v0.7.0', sha: HEAD, status: 'running' } }],
        ['GET', 'https://gitlab.com/api/v4/user', { json: { id: 1, username: 'you' } }],
        ['POST', `${API}/pipelines/47/retry`, { status: 201, json: { id: 47 } }],
      ])
      const [run] = yield* host.runs(repo, 'v0.7.0')
      assert.deepStrictEqual(
        run?.gates.map((gate) => [gate.id, gate.name, gate.kind]),
        [
          ['41', 'production', 'deployment'],
          ['8', 'publish', 'manual_job'],
        ],
      )
      const refused = yield* Effect.flip(host.approveRun(repo, run!, run!.gates[0]!))
      assert.strictEqual(refused.reason, 'forbidden')
      assert.include(refused.message, 'https://gitlab.com/j/7')
      refuse = false
      yield* host.approveRun(repo, run!, run!.gates[0]!)
      assert.deepInclude(sent.find((one) => one.url.endsWith('/approval') && one.body !== undefined)?.body as object, {
        status: 'approved',
      })
      yield* host.approveRun(repo, run!, run!.gates[1]!)
      assert.isTrue(sent.some((one) => one.url === `${API}/jobs/8/play`))
      assert.isTrue(yield* host.rerunFailed(repo, run!))
    }),
  )

  it.effect('keeps a playable job on a successful pipeline when deployment approvals are unavailable', () =>
    Effect.gen(function* () {
      const tag = 'v0.7.0'
      const { host, sent } = gitlab([
        [
          'GET',
          `${API}/pipelines?ref=${tag}&order_by=id&sort=desc&per_page=20`,
          { json: ['success', 'failed', 'canceled', 'canceling', 'skipped'].map((status, id) => ({ id, status, ref: tag })) },
        ],
        ['GET', `${API}/pipelines/0/jobs?scope[]=manual`, { json: [{ id: 20, name: 'publish' }] }],
        ['GET', `${API}/deployments?status=blocked&order_by=updated_at&sort=desc&per_page=50`, { status: 403, json: {} }],
      ])
      const runs = yield* host.runs(repo, tag)
      assert.deepStrictEqual(
        runs.map((run) => run.state),
        ['passed', 'failed', 'cancelled', 'cancelled', 'skipped'],
      )
      assert.deepStrictEqual(runs[0]?.gates, [{ id: '20', name: 'publish', kind: 'manual_job', approvable: true, url: null }])
      assert.isTrue(runs.slice(1).every((run) => run.gates.length === 0))
      assert.lengthOf(sent, 3)
    }),
  )

  it.effect('reads a release, a run and a commit with little said of them, and makes one named by its tag', () =>
    Effect.gen(function* () {
      const { host, sent } = gitlab([
        ['GET', `${API}/repository/commits/main`, { json: { id: HEAD } }],
        [
          'GET',
          `${API}/releases/v0.7.0`,
          { json: { tag_name: 'v0.7.0', assets: { links: [{ name: 'a.zip', url: 'https://gitlab.com/a' }, { name: 'b' }] } } },
        ],
        ['GET', `${API}/releases/v0.8.0`, { status: 404 }],
        ['POST', `${API}/releases`, { status: 201, json: { tag_name: 'v0.8.0' } }],
        [
          'GET',
          `${API}/pipelines?ref=main&order_by=id&sort=desc&per_page=20`,
          {
            json: [
              { id: 47, status: 'running' },
              { id: 48, status: 'manual' },
            ],
          },
        ],
        ['GET', `${API}/pipelines/47/jobs?scope[]=manual`, { json: [] }],
        ['GET', `${API}/pipelines/48/jobs?scope[]=manual`, { json: [{ id: 7, name: 'deploy' }] }],
        ['GET', /\/deployments\?/, { json: [{ id: 41, deployable: { id: 7 } }] }],
      ])
      assert.strictEqual(yield* host.commitOf(repo, 'main'), HEAD)
      assert.deepInclude(yield* host.release(repo, 'v0.7.0'), {
        name: null,
        files: [
          { name: 'a.zip', size: null, url: 'https://gitlab.com/a' },
          { name: 'b', size: null, url: null },
        ],
      })
      yield* host.publishRelease(repo, 'v0.8.0', {})
      assert.deepStrictEqual(sent.at(-1)?.body, { tag_name: 'v0.8.0', name: 'v0.8.0' })
      const [running, waiting] = yield* host.runs(repo, 'main')
      assert.deepStrictEqual(running, { id: '47', name: 'Pipeline 47', ref: '', sha: null, state: 'running', url: null, gates: [] })
      const gate = { id: '41', name: 'deploy', kind: 'deployment', approvable: true, url: null } as const
      assert.deepStrictEqual(waiting?.gates, [gate])
      const asked = sent.length
      const refused = yield* Effect.flip(host.approveRun(repo, waiting!, { ...gate, approvable: false }))
      assert.strictEqual(refused.reason, 'forbidden')
      assert.lengthOf(sent, asked)
    }),
  )

  it.effect('says an approval GitLab calls a bad request is one the account can’t give, a job it can’t play what it is', () =>
    Effect.gen(function* () {
      const { host } = gitlab([
        ['POST', `${API}/deployments/41/approval`, { status: 400, json: { message: 'Already approved' } }],
        ['POST', `${API}/jobs/8/play`, { status: 400, json: { message: 'Unplayable Job' } }],
      ])
      const run = { id: '47', name: 'Pipeline 47', ref: '', sha: null, state: 'running', url: null, gates: [] } as const
      const gate = { id: '41', name: 'deploy', kind: 'deployment', approvable: true, url: null } as const
      assert.include((yield* Effect.flip(host.approveRun(repo, run, gate))).message, 'can’t approve deploy')
      const unplayable = yield* Effect.flip(host.approveRun(repo, run, { ...gate, id: '8', kind: 'manual_job' }))
      assert.include(unplayable.message, 'Unplayable Job')
    }),
  )

  it.effect('takes a tag made meanwhile on its commit, and refuses one made elsewhere or that isn’t there', () =>
    Effect.gen(function* () {
      const pushing = (made: string | null) => {
        let asked = 0
        const { host } = gitlab([
          [
            'GET',
            `${API}/repository/tags/v0.7.0`,
            () => (asked++ === 0 || made === null ? { status: 404 } : { json: { name: 'v0.7.0', commit: { id: made } } }),
          ],
          ['POST', `${API}/repository/tags`, { status: 400, json: { message: 'Tag v0.7.0 already exists' } }],
        ])
        return host.pushTag(repo, { name: 'v0.7.0', commit: HEAD })
      }
      assert.strictEqual((yield* pushing(HEAD)).commit, HEAD)
      assert.include((yield* Effect.flip(pushing(OTHER))).message, 'is on 7638417d already')
      assert.include((yield* Effect.flip(pushing(null))).message, 'already exists')
    }),
  )
})

describe('Bitbucket Cloud’s releases', () => {
  const API = 'https://api.bitbucket.org/2.0/repositories/meridian/desktop'
  const repo = repository('https://bitbucket.org/meridian/desktop', ['meridian', 'desktop'])
  const cloud = (routes: ReadonlyArray<Route>) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: makeBitbucketCloud({
        fetch,
        apiUrl: 'https://api.bitbucket.org/2.0',
        webUrl: 'https://bitbucket.org',
        credential: Effect.succeed({ kind: 'basic', user: 'you@meridian.dev', token: 'ATATT3x' }),
      }),
      sent,
    }
  }

  it.effect('distinguishes paused, running, passed, stopped and failed pipelines and only lists waits for the requested tag', () =>
    Effect.gen(function* () {
      const tag = 'v0.7.0'
      const run = (build_number: number, state: unknown, ref: unknown = tag, hash: unknown = HEAD) => ({
        uuid: `pipeline-${build_number}`,
        build_number,
        state,
        target: { ref_name: ref, commit: { hash } },
      })
      const { host, sent } = cloud([
        [
          'GET',
          `${API}/pipelines?target.ref_name=${tag}&sort=-created_on&pagelen=20`,
          {
            json: {
              values: [
                run(1, { name: 'IN_PROGRESS', stage: { name: 'PAUSED' } }),
                run(2, { name: 'RUNNING' }),
                run(3, { name: 'COMPLETED', result: { name: 'SUCCESSFUL' } }),
                run(4, { name: 'COMPLETED', result: { name: 'STOPPED' } }),
                run(5, { name: 'COMPLETED' }, tag, null),
                run(6, null, 'another-tag'),
                run(7, null, null),
              ],
            },
          },
        ],
        [
          'GET',
          `${API}/pipelines/1/steps?pagelen=100`,
          {
            json: {
              values: [
                { uuid: 'unnamed', trigger: { type: 'manual' } },
                { uuid: 'finished', trigger: { type: 'manual' }, state: { name: 'COMPLETED' } },
                { uuid: 'automatic', state: { name: 'PENDING' } },
              ],
            },
          },
        ],
      ])
      const out = yield* host.runs(repo, tag)
      assert.deepStrictEqual(
        out.map(({ id, state, sha, gates }) => [id, state, sha, gates.map(({ name }) => name)]),
        [
          ['1', 'queued', HEAD, ['a manual step']],
          ['2', 'running', HEAD, []],
          ['3', 'passed', HEAD, []],
          ['4', 'cancelled', HEAD, []],
          ['5', 'failed', null, []],
        ],
      )
      assert.deepStrictEqual(
        sent.filter(({ url }) => url.includes('/steps')).map(({ url }) => url),
        [`${API}/pipelines/1/steps?pagelen=100`],
      )
    }),
  )

  it.effect('uses a discovered tag without rewriting it and treats a missing tag as absent', () =>
    Effect.gen(function* () {
      const tag = 'release/7'
      const { host, sent } = cloud([
        ['GET', `${API}/refs/tags/release%2F7`, { json: { name: tag, target: { hash: HEAD } } }],
        ['GET', `${API}/refs/tags/missing`, { status: 404, json: { error: { message: 'Not found' } } }],
        ['DELETE', `${API}/refs/tags/missing`, { status: 404, json: { error: { message: 'Not found' } } }],
      ])
      assert.deepStrictEqual(yield* host.pushTag(repo, { name: tag, commit: HEAD }), {
        name: tag,
        commit: HEAD,
        url: `${repo.webUrl}/src/release%2F7`,
      })
      const taken = yield* Effect.flip(host.pushTag(repo, { name: tag, commit: OTHER }))
      assert.include(taken.message, 'Moving a tag must be asked for')
      assert.isNull(yield* host.release(repo, 'missing'))
      yield* host.deleteTag(repo, 'missing')
      assert.deepStrictEqual(
        sent.map(({ method }) => method),
        ['GET', 'GET', 'GET', 'DELETE'],
      )
    }),
  )

  it.effect('resolves the branch tip and replaces an existing tag only when movement was requested', () =>
    Effect.gen(function* () {
      const tag = 'v0.7.0'
      const { host, sent } = cloud([
        ['GET', `${API}/commit/release%2F7`, { json: { hash: HEAD } }],
        ['GET', `${API}/refs/tags/${tag}`, { json: { name: tag, target: { hash: OTHER } } }],
        ['DELETE', `${API}/refs/tags/${tag}`, { status: 204 }],
        ['POST', `${API}/refs/tags`, { status: 201, json: { name: tag, target: { hash: HEAD } } }],
      ])
      const commit = yield* host.commitOf(repo, 'release/7')
      assert.strictEqual(commit, HEAD)
      assert.deepInclude(yield* host.pushTag(repo, { name: tag, commit, move: true }), { name: tag, commit })
      assert.deepStrictEqual(
        sent.slice(2).map(({ method, url, body }) => [method, url, body]),
        [
          ['DELETE', `${API}/refs/tags/${tag}`, undefined],
          ['POST', `${API}/refs/tags`, { name: tag, target: { hash: HEAD } }],
        ],
      )
    }),
  )

  it.effect('rereads a tag created concurrently and accepts it only at the requested commit', () =>
    Effect.gen(function* () {
      for (const commit of [HEAD, OTHER, null]) {
        let reads = 0
        const { host, sent } = cloud([
          [
            'GET',
            `${API}/refs/tags/v0.7.0`,
            () =>
              reads++ === 0 || commit === null
                ? { status: 404, json: { error: { message: 'Not found' } } }
                : { json: { name: 'v0.7.0', target: { hash: commit } } },
          ],
          ['POST', `${API}/refs/tags`, { status: 400, json: { error: { message: 'Tag already exists' } } }],
        ])
        const result = yield* Effect.result(host.pushTag(repo, { name: 'v0.7.0', commit: HEAD }))
        if (commit === HEAD) {
          assert.strictEqual(result._tag, 'Success')
          if (result._tag === 'Success') assert.strictEqual(result.success.commit, HEAD)
        } else {
          assert.strictEqual(result._tag, 'Failure')
          if (result._tag === 'Failure') assert.include(result.failure.message, commit === null ? 'Tag already exists' : commit.slice(0, 8))
        }
        assert.deepStrictEqual(
          sent.map(({ method }) => method),
          ['GET', 'POST', 'GET'],
        )
      }
    }),
  )

  it.effect('puts the files in Downloads once each, and links the manual step that only the person runs', () =>
    Effect.gen(function* () {
      const there = [{ name: 'Althar-0.7.0.zip', size: 3, links: { self: { href: 'https://bitbucket.org/d/zip' } } }]
      const { host, sent } = cloud([
        [
          'GET',
          `${API}/refs/tags/v0.7.0`,
          { json: { name: 'v0.7.0', target: { hash: HEAD }, links: { html: { href: 'https://bitbucket.org/t' } } } },
        ],
        ['GET', `${API}/downloads?pagelen=100`, () => ({ json: { values: there } })],
        [
          'POST',
          `${API}/downloads`,
          () => {
            there.push({ name: 'Althar-0.7.0.dmg', size: 3, links: { self: { href: 'https://bitbucket.org/d/dmg' } } })
            return { status: 201 }
          },
        ],
        [
          'GET',
          `${API}/pipelines?target.ref_name=v0.7.0&sort=-created_on&pagelen=20`,
          {
            json: {
              values: [
                {
                  uuid: '{p}',
                  build_number: 12,
                  state: { name: 'PAUSED' },
                  target: { ref_name: 'v0.7.0', ref_type: 'tag', commit: { hash: HEAD } },
                },
              ],
            },
          },
        ],
        [
          'GET',
          `${API}/pipelines/12/steps?pagelen=100`,
          {
            json: {
              values: [
                { uuid: '{a}', name: 'build', state: { name: 'COMPLETED' } },
                { uuid: '{b}', name: 'Publish', state: { name: 'PENDING' }, trigger: { type: 'pipeline_step_trigger_manual' } },
              ],
            },
          },
        ],
        ['GET', `${API}/pipelines/12`, { json: { uuid: '{p}', build_number: 12, target: { ref_name: 'v0.7.0', type: 'x' } } }],
        ['POST', `${API}/pipelines`, { status: 201, json: {} }],
      ])
      assert.strictEqual(host.releasing, 'downloads')
      assert.deepInclude(yield* host.release(repo, 'v0.7.0'), { state: 'tagged', url: 'https://bitbucket.org/meridian/desktop/downloads/' })
      const file = (name: string) => ({ name, bytes: new Uint8Array([1, 2, 3]), mediaType: 'application/octet-stream' })
      const out = yield* host.publishRelease(repo, 'v0.7.0', { files: [file('Althar-0.7.0.zip'), file('Althar-0.7.0.dmg')] })
      assert.deepStrictEqual(
        out.files.map((one) => one.name),
        ['Althar-0.7.0.zip', 'Althar-0.7.0.dmg'],
      )
      const uploads = sent.filter((one) => one.method === 'POST' && one.url === `${API}/downloads`)
      assert.lengthOf(uploads, 1, 'the zip was there already')
      assert.match(uploads[0]?.headers['content-type'] ?? '', /^multipart\/form-data; boundary=althar-/)
      assert.include(new TextDecoder().decode(uploads[0]?.bytes), 'name="files"; filename="Althar-0.7.0.dmg"')

      const [run] = yield* host.runs(repo, 'v0.7.0')
      assert.deepStrictEqual(run?.gates, [
        {
          id: '{b}',
          name: 'Publish',
          kind: 'manual_step',
          approvable: false,
          url: 'https://bitbucket.org/meridian/desktop/pipelines/results/12',
        },
      ])
      const refused = yield* Effect.flip(host.approveRun(repo, run!, run!.gates[0]!))
      assert.include(refused.message, 'no API to run the manual step Publish')
      assert.include(refused.message, 'https://bitbucket.org/meridian/desktop/pipelines/results/12')
      assert.isTrue(yield* host.rerunFailed(repo, run!))
      assert.deepStrictEqual(sent.at(-1)?.body, { target: { ref_name: 'v0.7.0', type: 'x' } })
    }),
  )

  it.effect('refuses a release with no files, and says one whose tag it can’t find is where its files went', () =>
    Effect.gen(function* () {
      const { host, sent } = cloud([
        ['GET', `${API}/refs/tags/v0.7.0`, { status: 404 }],
        ['GET', `${API}/downloads?pagelen=100`, { json: { values: [{ name: 'a.zip' }] } }],
      ])
      assert.strictEqual((yield* Effect.flip(host.publishRelease(repo, 'v0.7.0', {}))).reason, 'rejected')
      assert.lengthOf(
        sent.filter((one) => one.method !== 'GET'),
        0,
      )
      const file = { name: 'a.zip', bytes: new Uint8Array([1]), mediaType: 'application/zip' }
      assert.deepInclude(yield* host.publishRelease(repo, 'v0.7.0', { files: [file] }), {
        id: 'v0.7.0',
        state: 'tagged',
        url: 'https://bitbucket.org/meridian/desktop/downloads/',
      })
      const run = { id: '12', name: 'Pipeline 12', ref: '', sha: null, state: 'queued', url: null, gates: [] } as const
      const gate = { id: '{b}', name: 'Publish', kind: 'manual_step', approvable: false, url: null } as const
      assert.notInclude((yield* Effect.flip(host.approveRun(repo, run, gate))).message, 'Its button')
    }),
  )
})

describe('Bitbucket Data Center’s releases', () => {
  const SERVER = 'https://bitbucket.example.com'
  const API = `${SERVER}/rest/api/latest/projects/MER/repos/desktop`
  const GIT = `${SERVER}/rest/git/latest/projects/MER/repos/desktop`
  const repo = repository(`${SERVER}/projects/MER/repos/desktop`, ['MER', 'desktop'])
  const center = (routes: ReadonlyArray<Route>) => {
    const { fetch, sent } = stubFetch(routes)
    return {
      host: makeBitbucketDataCenter({
        fetch,
        apiUrl: `${SERVER}/rest/api/latest`,
        webUrl: SERVER,
        credential: Effect.succeed({ kind: 'bearer', token: 'BBDC-t' }),
      }),
      sent,
    }
  }

  it.effect('makes the tag through its git API, which is the release, and says the builds are another service’s', () =>
    Effect.gen(function* () {
      let at: string | null = null
      const { host, sent } = center([
        [
          'GET',
          `${API}/tags/v0.7.0`,
          () =>
            at === null
              ? { status: 404, json: { errors: [{ message: 'Tag v0.7.0 does not exist' }] } }
              : { json: { id: 'refs/tags/v0.7.0', displayId: 'v0.7.0', latestCommit: at } },
        ],
        [
          'POST',
          `${GIT}/tags`,
          (request) => {
            at = (request.body as { startPoint: string }).startPoint
            return { json: { displayId: 'v0.7.0', latestCommit: at } }
          },
        ],
        ['GET', `${API}/commits/v0.7.0`, { json: { id: HEAD } }],
        [
          'GET',
          /build-status\/latest\/commits\//,
          { json: { values: [{ key: 'REL', name: 'Release', state: 'FAILED', url: 'https://ci.example/REL' }], isLastPage: true } },
        ],
      ])
      assert.strictEqual(host.releasing, 'tag')
      yield* host.pushTag(repo, { name: 'v0.7.0', commit: HEAD })
      assert.deepStrictEqual(sent.find((one) => one.method === 'POST')?.body, { name: 'v0.7.0', startPoint: HEAD, message: '' })
      assert.deepInclude(yield* host.release(repo, 'v0.7.0'), { state: 'tagged' })
      assert.include((yield* Effect.flip(host.publishRelease(repo, 'v0.7.0', {}))).message, 'the tag is the release')
      const [run] = yield* host.runs(repo, 'v0.7.0')
      assert.deepInclude(run, { id: 'REL', state: 'failed', sha: HEAD, gates: [] })
      const rerun = yield* Effect.flip(host.rerunFailed(repo, run!))
      assert.include(rerun.message, 'https://ci.example/REL')
      const approve = yield* Effect.flip(
        host.approveRun(repo, run!, { id: 'x', name: 'Release', kind: 'environment', approvable: true, url: null }),
      )
      assert.include(approve.message, 'only it can approve it')
      assert.include(approve.message, 'Its page')
    }),
  )

  it.effect('treats a missing tag as no release, moves one only when asked, and names a build that has no page', () =>
    Effect.gen(function* () {
      let commit: string | null = null
      const { host, sent } = center([
        [
          'GET',
          `${API}/tags/v0.7.0`,
          () =>
            commit === null
              ? { status: 404, json: { errors: [{ message: 'Tag v0.7.0 does not exist' }] } }
              : { json: { displayId: 'v0.7.0', latestCommit: commit } },
        ],
        [
          'DELETE',
          `${GIT}/tags/v0.7.0`,
          () => {
            commit = null
            return { status: 204 }
          },
        ],
        [
          'POST',
          `${GIT}/tags`,
          (request) => {
            commit = (request.body as { startPoint: string }).startPoint
            return { json: { displayId: 'v0.7.0', latestCommit: commit } }
          },
        ],
        ['GET', `${API}/commits/main`, { json: { id: HEAD } }],
        ['GET', /build-status\/latest\/commits\//, { json: { values: [{ key: 'REL', state: 'SUCCESSFUL' }], isLastPage: true } }],
      ])
      assert.isNull(yield* host.release(repo, 'v0.7.0'))
      commit = OTHER
      assert.strictEqual((yield* host.tag(repo, 'v0.7.0'))?.commit, OTHER)
      const taken = yield* Effect.flip(host.pushTag(repo, { name: 'v0.7.0', commit: HEAD }))
      assert.include(taken.message, 'Moving a tag must be asked for')
      assert.isUndefined(sent.find((one) => one.method === 'DELETE'))
      const moved = yield* host.pushTag(repo, { name: 'v0.7.0', commit: HEAD, move: true })
      assert.strictEqual(moved.commit, HEAD)
      assert.deepStrictEqual(
        sent.filter((one) => one.method !== 'GET').map((one) => one.method),
        ['DELETE', 'POST'],
      )
      // Already where it was asked to be: nothing is written again.
      yield* host.pushTag(repo, { name: 'v0.7.0', commit: HEAD })
      assert.lengthOf(
        sent.filter((one) => one.method === 'POST'),
        1,
      )
      yield* host.deleteTag(repo, 'gone')
      const [run] = yield* host.runs(repo, 'main')
      assert.deepInclude(run, { id: 'REL', name: 'REL', url: null, state: 'passed' })
      const rerun = yield* Effect.flip(host.rerunFailed(repo, run!))
      assert.notInclude(rerun.message, 'Its page')
    }),
  )

  it.effect('reads the commit a ref names, and says a build with no page is another service’s', () =>
    Effect.gen(function* () {
      const { host } = center([['GET', `${API}/commits/main`, { json: { id: HEAD } }]])
      assert.strictEqual(yield* host.commitOf(repo, 'main'), HEAD)
      const run = { id: 'REL', name: 'Release', ref: '', sha: null, state: 'failed', url: null, gates: [] } as const
      const gate = { id: 'x', name: 'Release', kind: 'environment', approvable: true, url: null } as const
      const refused = yield* Effect.flip(host.approveRun(repo, run, gate))
      assert.include(refused.message, 'only it can approve it')
      assert.notInclude(refused.message, 'Its page')
    }),
  )
})
