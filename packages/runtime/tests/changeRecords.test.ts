import { assert, describe, it } from '@effect/vitest'
import { type ChangeRequest, ConnectorFailed } from '@althar/connectors'
import { Cause, Duration } from 'effect'

import {
  checksFailed,
  countOf,
  couldntFetch,
  couldntRead,
  filesWord,
  gitLineOf,
  gitSaidOf,
  listenDue,
  pushedWords,
  QUIET_AFTER,
  QUIET_SLOWER,
  refusalOf,
  samePath,
  severalFailed,
  type Snapshot,
  snapshotOf,
  sourceOf,
} from '../src/changeRecords'
import { NotConnected } from '../src/Connections'
import { GitFailed, NotFound } from '../src/errors'

const words = { noun: 'pull request', short: 'PR', prefix: '#' }

const change = (over: Partial<ChangeRequest> = {}): ChangeRequest => ({
  id: 'pr_1',
  number: 12,
  title: 'Say Start, not Strat',
  body: '',
  url: 'https://github.test/meridian/api/pull/12',
  state: 'open',
  draft: false,
  source: 'althar/run-menu',
  target: 'main',
  headSha: 'abc123',
  author: null,
  additions: 3,
  deletions: 1,
  changedFiles: 1,
  updatedAt: '2026-11-06T14:03:00.000Z',
  ...over,
})

const snapshot = (over: Partial<Snapshot> = {}): Snapshot => ({
  ...snapshotOf(change(), ['meridian', 'api'], words, null),
  ...over,
})

describe('a change as Althar keeps it', () => {
  it('takes two paths for one repository whatever their case, and none that differs', () => {
    assert.isTrue(samePath(['Meridian', 'API'], ['meridian', 'api']))
    assert.isFalse(samePath(['meridian', 'api'], ['meridian', 'web']))
    assert.isFalse(samePath(['meridian'], ['meridian', 'api']))
  })

  it('reads its branch from what it last saw, else the task’s own', () => {
    assert.strictEqual(sourceOf(snapshot(), 'althar/other'), 'althar/run-menu')
    const { source: _source, ...old } = snapshot()
    assert.strictEqual(sourceOf(old, 'althar/task-branch'), 'althar/task-branch')
  })

  it('keeps what the host says now, and where its branch is, as last said where it says nothing now', () => {
    const plain = snapshotOf(change(), ['meridian', 'api'], words, null)
    assert.strictEqual(plain.conflicts, null)
    assert.isUndefined(plain.queued)
    assert.isUndefined(plain.head)
    assert.isUndefined(plain.maintainerEdit)
    assert.isUndefined(plain.rules)

    const rules = { sha: 'abc123', at: '2026-11-06T14:00:00.000Z' } as unknown as NonNullable<Snapshot['rules']>
    const before = snapshot({ head: ['contributor', 'api'], maintainerEdit: true, rules })
    // The host says nothing of its head now: the one last said stays, with the maintainers' edit and the rules.
    const kept = snapshotOf(change({ conflicts: true, queued: true }), ['meridian', 'api'], words, null, before)
    assert.strictEqual(kept.conflicts, true)
    assert.isTrue(kept.queued)
    assert.deepStrictEqual(kept.head, ['contributor', 'api'])
    assert.isTrue(kept.maintainerEdit)
    assert.strictEqual(kept.rules, rules)

    // The host says where its branch is now, even its own (null): that wins.
    assert.isNull(snapshotOf(change({ headRepository: null }), ['meridian', 'api'], words, null, before).head)
    assert.deepStrictEqual(snapshotOf(change({ headRepository: ['fork', 'api'] }), ['meridian', 'api'], words, null, before).head, [
      'fork',
      'api',
    ])
    // Out of the queue, not said so; and once it isn't open, what merging needs is no more.
    const merged = snapshotOf(change({ state: 'merged', queued: false }), ['meridian', 'api'], words, null, before)
    assert.isUndefined(merged.queued)
    assert.isUndefined(merged.rules)
    // A maintainers' edit not kept before isn't made up.
    assert.isUndefined(snapshotOf(change(), ['meridian', 'api'], words, null, snapshot({ maintainerEdit: false })).maintainerEdit)
  })

  it('copies its repository and words, so a later change to either leaves it alone', () => {
    const repository = ['meridian', 'api']
    const own = { ...words }
    const kept = snapshotOf(change(), repository, own, null)
    repository.push('more')
    own.prefix = '!'
    assert.deepStrictEqual(kept.repository, ['meridian', 'api'])
    assert.strictEqual(kept.words.prefix, '#')
  })
})

describe('when a listened change is asked again', () => {
  const every = Duration.seconds(30)
  const quiet = Duration.toMillis(QUIET_AFTER)
  const now = 10 * quiet

  it('asks one never asked at once', () => {
    assert.isTrue(listenDue({ now, polledAt: undefined, newsAt: now, every }))
  })

  it('asks one with news every turn, with half a turn’s slack', () => {
    assert.isTrue(listenDue({ now, polledAt: now - 30_000, newsAt: now - 1000, every }))
    assert.isTrue(listenDue({ now, polledAt: now - 15_000, newsAt: now - 1000, every }))
    assert.isFalse(listenDue({ now, polledAt: now - 14_999, newsAt: now - 1000, every }))
  })

  it('asks a quiet one only every few turns', () => {
    const slower = 30_000 * QUIET_SLOWER
    assert.isFalse(listenDue({ now, polledAt: now - 30_000, newsAt: now - quiet, every }))
    assert.isTrue(listenDue({ now, polledAt: now - slower, newsAt: now - quiet, every }))
    assert.isFalse(listenDue({ now, polledAt: now - (slower - 15_001), newsAt: now - quiet, every }))
  })
})

describe('a change’s words', () => {
  it('names one failing check, and counts several', () => {
    assert.strictEqual(checksFailed(['lint']), 'lint failed')
    assert.strictEqual(checksFailed(['lint', 'test']), '2 checks failed')
    assert.strictEqual(checksFailed([]), '0 checks failed')
  })

  it('counts one, and several', () => {
    assert.strictEqual(countOf(1, 'pull request'), '1 pull request')
    assert.strictEqual(countOf(0, 'pull request'), '0 pull requests')
    assert.strictEqual(countOf(3, 'commit'), '3 commits')
  })

  it('says a branch pushed by its name, once however often, and several by their count', () => {
    assert.strictEqual(pushedWords(['althar/a', 'althar/a']), 'Pushed althar/a.')
    assert.strictEqual(pushedWords(['althar/a', 'althar/b', 'althar/a']), 'Pushed 2 branches.')
  })

  it('names up to five files, and counts the rest', () => {
    assert.strictEqual(filesWord(['a.ts']), 'a.ts')
    assert.strictEqual(filesWord(['a', 'b', 'c', 'd', 'e']), 'a, b, c, d, e')
    assert.strictEqual(filesWord(['a', 'b', 'c', 'd', 'e', 'f', 'g']), 'a, b, c, d, e and 2 more')
  })
})

describe('a host’s no in one repository of several', () => {
  const failed = (over: Partial<ConstructorParameters<typeof ConnectorFailed>[0]> = {}) =>
    new ConnectorFailed({ product: 'github', reason: 'rejected', message: 'Validation failed', ...over })

  it('says which repository, and nothing of others where none opened', () => {
    const said = severalFailed('meridian/web', failed(), [{ kind: 'pushed' }, { kind: 'opened' }])
    assert.strictEqual(said.message, 'in meridian/web: Validation failed')
    assert.strictEqual(said.reason, 'rejected')
    assert.strictEqual(said.product, 'github')
    assert.isUndefined(said.status)
    assert.isUndefined(said.retryAt)
    assert.isUndefined(said.scope)
    assert.isUndefined(said.sizeLimit)
  })

  it('names the one open already, or the several, and keeps what the host said of its failure', () => {
    const one = severalFailed('meridian/web', failed({ status: 422 }), [{ kind: 'opened', change: snapshot() }, { kind: 'nothing' }])
    assert.strictEqual(one.message, 'in meridian/web: Validation failed; meridian/api #12 is open')
    assert.strictEqual(one.status, 422)
    const several = severalFailed(
      'meridian/web',
      failed({ reason: 'rate_limited', retryAt: '2026-11-06T15:00:00.000Z', scope: 'repo', sizeLimit: 1024 }),
      [
        { kind: 'opened', change: snapshot() },
        { kind: 'opened', change: snapshot({ number: 4, repository: ['meridian', 'docs'], words: { ...words, prefix: '!' } }) },
      ],
    )
    assert.strictEqual(several.message, 'in meridian/web: Validation failed; meridian/api #12, meridian/docs !4 are open')
    assert.strictEqual(several.retryAt, '2026-11-06T15:00:00.000Z')
    assert.strictEqual(several.scope, 'repo')
    assert.strictEqual(several.sizeLimit, 1024)
  })
})

describe('what git said, for a card', () => {
  const git = (over: Partial<ConstructorParameters<typeof GitFailed>[0]> = {}) =>
    new GitFailed({ args: ['fetch', 'origin', 'main'], cwd: '/work/api', stderr: '', ...over })

  it('takes git’s most telling line, else how it ended', () => {
    assert.strictEqual(gitLineOf(git({ stderr: 'hint: x\nfatal: couldn’t find remote ref main\n' })), 'couldn’t find remote ref main')
    assert.strictEqual(gitLineOf(git({ code: 128 })), 'git fetch: failed with code 128')
  })

  it('says a fetch or a read that failed with what git said, as a sentence', () => {
    assert.strictEqual(
      couldntFetch('main', git({ stderr: 'fatal: couldn’t find remote ref main' })),
      'Althar couldn’t fetch main to merge it with the branch here: couldn’t find remote ref main.',
    )
    assert.strictEqual(
      couldntRead(git({ args: ['rev-parse', 'HEAD'], stderr: 'fatal: not a git repository!' })),
      'Althar couldn’t read the branch here: not a git repository!',
    )
  })

  it('says git’s line for a git failure, and what went wrong for anything else', () => {
    assert.strictEqual(gitSaidOf(Cause.fail(git({ stderr: 'error: cannot lock ref' }))), 'cannot lock ref.')
    assert.notInclude(gitSaidOf(Cause.fail(new Error('the disk is full'))), 'git')
    assert.include(gitSaidOf(Cause.fail(new Error('the disk is full'))), 'disk is full')
  })
})

describe('why a lead’s pull request tool can’t', () => {
  it('says there is no pull request yet, or no connection, in words for the lead', () => {
    assert.include(refusalOf(new NotFound({ kind: 'pull request', id: 'task_1' })), 'no pull request yet')
    const unconnected = 'isn’t connected to this repository’s host'
    assert.include(refusalOf(new NotConnected({ product: 'github', what: 'a remote' })), unconnected)
    assert.include(refusalOf(new NotFound({ kind: 'connection', id: 'c_1' })), unconnected)
  })

  it('passes on what the host said, and leaves anything else to whoever called', () => {
    assert.strictEqual(
      refusalOf(new ConnectorFailed({ product: 'github', reason: 'forbidden', message: 'Resource not accessible' })),
      'The code host said: Resource not accessible',
    )
    assert.isUndefined(refusalOf(new NotFound({ kind: 'task', id: 'task_1' })))
    assert.isUndefined(refusalOf(new Error('boom')))
    assert.isUndefined(refusalOf(undefined))
  })
})
