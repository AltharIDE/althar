import { type ChangeRequest, ConnectorFailed } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Duration, Option } from 'effect'

import {
  checksFailed,
  countOf,
  couldntFetch,
  couldntRead,
  decodeAsked,
  filesWord,
  gitSaidOf,
  listenDue,
  pushedWords,
  QUIET_AFTER,
  refusalOf,
  samePath,
  severalFailed,
  type Snapshot,
  snapshotOf,
  sourceOf,
} from '../src/changeRecords'
import { NotConnected } from '../src/Connections'
import { GitFailed, NotFound } from '../src/errors'

/*
 * What a task's change says of itself, in a few words, and how what a host said of it is kept (changeRecords.ts): one
 * repository of several the host refused, naming the pull requests the others have open; when a quiet change is asked
 * again; checks, pushes and files counted; what git said where something failed; and a pull request as last seen, what
 * the host doesn't say now kept from before.
 */

const words = { noun: 'pull request', short: 'PR', prefix: '#' }

const change = (more: Partial<ChangeRequest> = {}): ChangeRequest => ({
  id: 'pr_1',
  number: 7,
  title: 'Retry the checkout',
  body: '',
  url: 'https://example.test/acme/web/pull/7',
  state: 'open',
  draft: false,
  source: 'althar/retry',
  target: 'main',
  headSha: 'abc',
  author: null,
  additions: 3,
  deletions: 1,
  changedFiles: 2,
  updatedAt: '2026-11-01T00:00:00.000Z',
  ...more,
})

const snapshot = (more: Partial<Snapshot> = {}): Snapshot => ({ ...snapshotOf(change(), ['acme', 'web'], words, null), ...more })

const failed = (stderr: string) => new GitFailed({ args: ['fetch', 'origin', 'main'], cwd: '/w', stderr, code: 128 })

describe('a host’s no to one repository of several', () => {
  const error = new ConnectorFailed({ product: 'github', reason: 'rejected', message: 'Validation failed' })

  it('names the pull requests the others have open, one or several, and none where none is', () => {
    const opened = (number: number) => ({ kind: 'opened', change: snapshot({ number, repository: ['acme', `r${number}`] }) })
    assert.strictEqual(severalFailed('acme/web', error, []).message, 'in acme/web: Validation failed')
    assert.strictEqual(
      severalFailed('acme/web', error, [opened(1), { kind: 'opened' }, { kind: 'failed' }]).message,
      'in acme/web: Validation failed; acme/r1 #1 is open',
    )
    assert.strictEqual(
      severalFailed('acme/web', error, [opened(1), opened(2)]).message,
      'in acme/web: Validation failed; acme/r1 #1, acme/r2 #2 are open',
    )
  })

  it('keeps what the host said of its no besides', () => {
    const full = new ConnectorFailed({
      product: 'github',
      reason: 'rate_limited',
      message: 'Slow down',
      status: 429,
      retryAt: '2026-11-01T00:01:00.000Z',
      scope: 'repo',
      sizeLimit: 10,
    })
    const said = severalFailed('acme/web', full, [])
    assert.deepInclude(said, {
      product: 'github',
      reason: 'rate_limited',
      status: 429,
      retryAt: '2026-11-01T00:01:00.000Z',
      scope: 'repo',
      sizeLimit: 10,
    })
    const bare = severalFailed('acme/web', error, [])
    for (const key of ['status', 'retryAt', 'scope', 'sizeLimit'] as const) assert.isUndefined(bare[key])
  })
})

describe('when a listened change is asked again', () => {
  const every = Duration.seconds(10)
  const now = 1_000_000_000

  it('is at once never asked, every turn while lively, and every few turns once quiet', () => {
    assert.isTrue(listenDue({ now, polledAt: undefined, newsAt: now, every }))
    assert.isTrue(listenDue({ now, polledAt: now - 5_000, newsAt: now - 1_000, every }))
    assert.isFalse(listenDue({ now, polledAt: now - 4_000, newsAt: now - 1_000, every }))
    const quiet = now - Duration.toMillis(QUIET_AFTER)
    assert.isFalse(listenDue({ now, polledAt: now - 10_000, newsAt: quiet, every }))
    assert.isTrue(listenDue({ now, polledAt: now - 95_000, newsAt: quiet, every }))
  })
})

describe('a change in a few words', () => {
  it('counts checks, pushes and files, one by name', () => {
    assert.strictEqual(checksFailed(['lint']), 'lint failed')
    assert.strictEqual(checksFailed(['lint', 'test']), '2 checks failed')
    assert.strictEqual(countOf(1, 'pull request'), '1 pull request')
    assert.strictEqual(countOf(3, 'pull request'), '3 pull requests')
    assert.strictEqual(pushedWords(['althar/a', 'althar/a']), 'Pushed althar/a.')
    assert.strictEqual(pushedWords(['althar/a', 'althar/b']), 'Pushed 2 branches.')
    assert.strictEqual(filesWord(['a', 'b']), 'a, b')
    assert.strictEqual(filesWord(['a', 'b', 'c', 'd', 'e', 'f', 'g']), 'a, b, c, d, e and 2 more')
  })

  it('knows one repository by its path whatever its case, and a pull request’s branch as last seen, else the task’s', () => {
    assert.isTrue(samePath(['Acme', 'Web'], ['acme', 'web']))
    assert.isFalse(samePath(['acme', 'web'], ['acme', 'api']))
    assert.strictEqual(sourceOf(snapshot(), 'althar/mine'), 'althar/retry')
    const { source: _, ...older } = snapshot()
    assert.strictEqual(sourceOf(older, 'althar/mine'), 'althar/mine')
  })

  it('reads a push request as kept, and nothing of one that isn’t', () => {
    assert.isTrue(Option.isNone(decodeAsked('not json')))
  })
})

describe('what git said where something failed', () => {
  it('says git’s most telling line, or how it ended, or what else went wrong', () => {
    assert.strictEqual(
      couldntFetch('main', failed("fatal: couldn't find remote ref main\n")),
      "Althar couldn’t fetch main to merge it with the branch here: couldn't find remote ref main.",
    )
    assert.match(couldntRead(failed('')), /^Althar couldn’t read the branch here: git fetch/)
    assert.include(gitSaidOf(Cause.fail(failed('fatal: no such branch\n'))), 'no such branch')
    assert.include(gitSaidOf(Cause.fail(new Error('The disk is full'))), 'The disk is full')
  })
})

describe('why a lead’s pull request tool can’t', () => {
  it('says so where it is the host’s or the person’s to put right, and nothing otherwise', () => {
    assert.include(refusalOf(new NotFound({ kind: 'pull request', id: 't' })) ?? '', 'no pull request yet')
    assert.include(refusalOf(new NotConnected({ product: 'github', what: 'a remote' })) ?? '', 'isn’t connected')
    assert.include(refusalOf(new NotFound({ kind: 'connection', id: 'c' })) ?? '', 'isn’t connected')
    assert.strictEqual(
      refusalOf(new ConnectorFailed({ product: 'github', reason: 'forbidden', message: 'No access' })),
      'The code host said: No access',
    )
    assert.isUndefined(refusalOf(new NotFound({ kind: 'task', id: 't' })))
    assert.isUndefined(refusalOf(new Error('else')))
  })
})

describe('a pull request as last seen', () => {
  const rules = { requiredChecks: null, needs: [], sha: 'abc', at: '2026-11-01T00:00:00.000Z' }

  it('keeps where its branch is, its maintainers’ edits and what merging needs from before where the host doesn’t say now', () => {
    const before = snapshot({ head: ['fork', 'web'], maintainerEdit: true, rules })
    const kept = snapshotOf(change({ queued: true }), ['acme', 'web'], words, null, before)
    assert.deepInclude(kept, { head: ['fork', 'web'], maintainerEdit: true, rules, queued: true, conflicts: null })
    // What the host says now wins; and once it is closed, what merging it needed is let go.
    const now = snapshotOf(change({ headRepository: null, conflicts: true, state: 'closed' }), ['acme', 'web'], words, null, before)
    assert.deepInclude(now, { head: null, maintainerEdit: true, conflicts: true })
    assert.notProperty(now, 'rules')
    assert.notProperty(now, 'queued')
    // With nothing from before, none of it is said.
    const fresh = snapshotOf(change(), ['acme', 'web'], words, null)
    for (const key of ['head', 'maintainerEdit', 'rules', 'queued']) assert.notProperty(fresh, key)
  })
})
