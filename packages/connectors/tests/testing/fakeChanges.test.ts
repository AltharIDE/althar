import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import type { ChangeRequest, Product } from '../../src/model/model'
import { always, branches, makeFakeService, pushedTo, told } from '../held'

/*
 * The fake's pull requests, as each host answers for them: read, listed, merged, queued, brought up to date and closed, by
 * Althar and by other people on the host. What a test makes the fake say of one it says by a table (`told`), so the Rust fake
 * is made to say the same (tests/held.ts).
 */

const PATH = ['meridian', 'api']

const opened = (product: Product = 'github', options: Parameters<typeof makeFakeService>[0] = {}) => {
  const fake = makeFakeService({ product, ...options })
  const repository = fake.addRepository(PATH)
  const change = fake.addPullRequest({ path: PATH, title: 'Rate-limit refunds', author: 'you', source: 'althar/refunds' })
  return { fake, repository, change }
}

const reasonOf = <A, R>(call: Effect.Effect<A, { readonly reason: string; readonly message: string }, R>) =>
  Effect.map(Effect.flip(call), ({ reason, message }) => `${reason}: ${message}`)

describe('the fake’s pull requests', () => {
  it.effect('are found by their branch and where it is, a fork’s apart from the repository’s own', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      const fork = { ...repository, id: 'fork-1', path: ['ana', 'api'] }
      assert.strictEqual((yield* fake.findChange(repository, 'althar/refunds'))?.number, change.number)
      assert.isNull(yield* fake.findChange(repository, 'althar/refunds', fork))
      const asked = { title: 'From a fork', body: 'It is.', source: 'althar/refunds', target: 'main', draft: false, from: fork }
      const theirs = yield* fake.openChange(repository, asked)
      assert.strictEqual((yield* fake.openChange(repository, asked)).number, theirs.number)
      assert.deepStrictEqual((yield* fake.findChanges(repository, 'althar/refunds', fork)).length, 1)
      assert.deepInclude(yield* fake.change(repository, theirs.number), { headRepository: ['ana', 'api'], maintainerEdits: false })
      assert.deepStrictEqual([fake.forkOf(change.number), fake.forkOf(theirs.number)], [null, 'ana/api'])
      fake.allowForkPush(theirs.number)
      assert.isTrue((yield* fake.change(repository, theirs.number)).maintainerEdits)
      fake.allowForkPush(theirs.number, false)
      fake.loseFork(theirs.number)
      assert.deepInclude(yield* fake.change(repository, theirs.number), { headRepository: [], maintainerEdits: false })
      assert.strictEqual(fake.changes.length, 2)
      assert.strictEqual(yield* reasonOf(fake.change(repository, 99)), 'not_found: No change 99')
      assert.strictEqual(yield* reasonOf(fake.repository(['nobody', 'here'])), 'not_found: No repository nobody/here')
    }),
  )

  it.effect('are opened on the host though the answer is lost on the way, and found again', () =>
    Effect.gen(function* () {
      const fake = makeFakeService()
      const repository = fake.addRepository(PATH)
      const asked = { title: 'Refunds', body: '', source: 'althar/refunds', target: 'main', draft: true }
      fake.loseAnswer('openChange')
      assert.strictEqual(yield* reasonOf(fake.openChange(repository, asked)), "unreachable: The fake openChange's answer was lost")
      const found = yield* fake.findChange(repository, 'althar/refunds')
      fake.loseAnswer('openChange')
      yield* Effect.flip(fake.openChange(repository, asked))
      assert.strictEqual((yield* fake.openChange(repository, asked)).number, found?.number)
    }),
  )

  it.effect('say what a test says the host does: the head, whether it conflicts, and what a merge needs', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened('github', {
        headOf: told<string | null>({ 1: 'c0ffee1', 2: null }) as (number: number) => string | null,
        conflictsOf: told({ 1: true }),
        rulesOf: always({ requiredChecks: ['test'], needs: [{ kind: 'approvals', state: 'unmet', have: 0, need: 1 }] } as const),
        saysHead: false,
      })
      const second = fake.addPullRequest({ path: PATH, title: 'Second', author: 'sam' })
      const read = yield* fake.change(repository, change.number)
      assert.deepInclude(read, { headSha: 'c0ffee1', conflicts: true })
      assert.isFalse('headRepository' in read)
      assert.isFalse('conflicts' in (yield* fake.change(repository, second.number)))
      assert.deepStrictEqual(yield* fake.mergeRules!(repository, change), {
        requiredChecks: ['test'],
        needs: [{ kind: 'approvals', state: 'unmet', have: 0, need: 1 }],
      })
      const listed = (yield* fake.listChanges(repository, { state: 'open', limit: 5 })).changes
      assert.deepStrictEqual(
        listed.map((one) => one.conflicts),
        [undefined, true],
      )
      // Opened by Althar, it is at the head the host says its branch has.
      const third = yield* fake.openChange(repository, { title: 'x', body: '', source: 'x', target: 'main', draft: false })
      assert.strictEqual(third.headSha, 'head-3')
    }),
  )

  it.effect('are at the head of their branch where pushes go, until someone puts one elsewhere', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened('github', {
        pushUrl: pushedTo('/remotes'),
        branchAt: branches({ '/remotes/meridian/api.git althar/refunds': 'c0ffee1', '/remotes/meridian/api.git x': 'beef001' }),
      })
      assert.strictEqual((yield* fake.change(repository, change.number)).headSha, 'c0ffee1')
      // One Althar opens is there from the first answer on, and one whose branch isn't there keeps the fake's own name.
      const asked = { title: 'x', body: '', target: 'main', draft: false }
      assert.strictEqual((yield* fake.openChange(repository, { ...asked, source: 'x' })).headSha, 'beef001')
      assert.strictEqual((yield* fake.openChange(repository, { ...asked, source: 'y' })).headSha, 'head-3')
      fake.pushByHand(2)
      assert.strictEqual((yield* fake.change(repository, 2)).headSha, 'beef001-pushed')
    }),
  )

  it.effect('are listed newest change first, narrowed by each filter, to what was asked for and to what the host reads', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      const outside = fake.addPullRequest({
        path: PATH,
        title: 'Send refunds back',
        author: 'Ana',
        fork: ['ana', 'api'],
        draft: true,
        reviewers: ['you', 'sam'],
        body: 'Said in full.',
        target: 'next',
        additions: 1,
        deletions: 2,
        changedFiles: 3,
        member: false,
      })
      const merged = fake.addPullRequest({ path: PATH, title: 'Old', author: 'sam', state: 'merged', fork: [] })
      const titles = (query: Partial<Parameters<typeof fake.listChanges>[1]>) =>
        Effect.map(fake.listChanges(repository, { state: 'all', limit: 5, ...query }), ({ changes, more }) => [
          ...changes.map((one) => one.number),
          more,
        ])
      assert.deepStrictEqual(yield* titles({}), [3, 2, 1, false])
      assert.deepStrictEqual(yield* titles({ state: 'open' }), [2, 1, false])
      assert.deepStrictEqual(yield* titles({ state: 'merged' }), [merged.number, false])
      assert.deepStrictEqual(yield* titles({ author: 'ana' }), [outside.number, false])
      assert.deepStrictEqual(yield* titles({ text: ' REFUNDS  back ' }), [2, false])
      assert.deepStrictEqual(yield* titles({ reviewRequested: true }), [2, false])
      assert.deepStrictEqual(yield* titles({ draft: true }), [2, false])
      assert.deepStrictEqual(yield* titles({ draft: false }), [3, 1, false])
      assert.deepStrictEqual(yield* titles({ updatedUntil: change.updatedAt }), [1, false])
      assert.deepStrictEqual(yield* titles({ limit: 1 }), [3, true])
      const [listed] = (yield* fake.listChanges(repository, { state: 'open', limit: 1 })).changes
      assert.deepInclude(listed, { body: '', forkOwner: 'ana', reviewDecision: null, checks: null, target: 'next' })
      const stops = makeFakeService({ listReads: 1 })
      const there = stops.addRepository(PATH)
      stops.addPullRequest({ path: PATH, title: 'One', author: 'ana' })
      stops.addPullRequest({ path: PATH, title: 'Two', author: 'sam' })
      assert.deepStrictEqual(yield* stops.listChanges(there, { state: 'open', author: 'ana', limit: 5 }), { changes: [], more: true })
    }),
  )

  it.effect('are listed with how their reviews and checks leave them', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      const listed = () =>
        Effect.map(fake.listChanges(repository, { state: 'open', limit: 5 }), ({ changes: [one] }) => [one?.reviewDecision, one?.checks])
      fake.setChecks(change.number, [{ name: 'test', state: 'passed' }])
      fake.reviewAs(change.number, 'ana', 'approved', 'Good.')
      assert.deepStrictEqual(yield* listed(), ['approved', 'passed'])
      fake.reviewAs(change.number, 'sam', 'changes_requested', 'Not yet.', { member: false })
      fake.setChecks(change.number, [
        { name: 'test', state: 'passed' },
        { name: 'lint', state: 'queued' },
      ])
      assert.deepStrictEqual(yield* listed(), ['changes_requested', 'running'])
      fake.reviewAs(change.number, 'sam', 'commented', '', { bot: true })
      fake.setChecks(change.number, [
        { name: 'test', state: 'running' },
        { name: 'lint', state: 'failed' },
      ])
      assert.deepStrictEqual(yield* listed(), ['approved', 'failed'])
    }),
  )

  it.effect('aren’t listed by a host that lists none, or for a connection without the scope', () =>
    Effect.gen(function* () {
      const none = opened('gitlab', { lists: false })
      const refused = yield* Effect.flip(none.fake.listChanges(none.repository, { state: 'open', limit: 5 }))
      assert.strictEqual(refused.reason, 'rejected')
      const lacks = opened('github', { listLacks: 'pull_requests:read' })
      assert.deepInclude(yield* Effect.flip(lacks.fake.listChanges(lacks.repository, { state: 'open', limit: 5 })), {
        reason: 'forbidden',
        status: 403,
        scope: 'pull_requests:read',
      })
    }),
  )

  it.effect('are edited, closed and opened again, by Althar and by hand, and their branch deleted once', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      assert.deepInclude(yield* fake.editChange(repository, change, { title: 'Refunds', body: 'Why.', base: 'next' }), {
        title: 'Refunds',
        body: 'Why.',
        target: 'next',
      })
      assert.strictEqual((yield* fake.editChange(repository, change, {})).title, 'Refunds')
      fake.editByHand(change.number, { title: 'Renamed' })
      fake.editByHand(change.number, { body: 'Said again.' })
      assert.match(yield* reasonOf(fake.deleteBranch(repository, change)), /^rejected: /)
      assert.strictEqual((yield* fake.closeChange(repository, change)).state, 'closed')
      assert.strictEqual((yield* fake.closeChange(repository, change)).state, 'closed')
      yield* fake.deleteBranch(repository, change)
      yield* fake.deleteBranch(repository, change)
      assert.deepStrictEqual(fake.branchesDeleted, [change.number])
      assert.strictEqual((yield* fake.reopenChange(repository, change)).state, 'open')
      assert.strictEqual((yield* fake.reopenChange(repository, change)).state, 'open')
      fake.close(change.number)
      fake.reopen(change.number)
      fake.close(99)
      fake.mergeByHand(change.number)
      fake.mergeByHand(change.number)
      assert.match(yield* reasonOf(fake.reopenChange(repository, change)), /^rejected: /)
      assert.throws(() => fake.mergeByHand(99), 'No change 99')
      const cloud = opened('bitbucket_cloud')
      cloud.fake.close(cloud.change.number)
      assert.match(yield* reasonOf(cloud.fake.reopenChange(cloud.repository, cloud.change)), /^rejected: /)
    }),
  )

  it.effect('are read as they were while a host’s replicas lag', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      fake.lagReads()
      fake.mergeByHand(change.number)
      assert.strictEqual((yield* fake.change(repository, change.number)).state, 'open')
      fake.catchUp()
      assert.deepInclude(yield* fake.change(repository, change.number), { state: 'merged', mergeCommit: 'merge-1' })
    }),
  )
})

describe('merging on the fake', () => {
  const at = (change: ChangeRequest, headSha: string | null) => ({ ...change, headSha })

  it.effect('refuses a way the repository hasn’t, a draft, one not open, and a head that moved on', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened()
      const merge = (how?: Parameters<typeof fake.merge>[2]) => reasonOf(fake.merge(repository, change, how))
      assert.strictEqual(yield* merge({ method: 'rebase' }), 'rejected: Merging by rebase isn’t allowed here')
      assert.strictEqual(yield* merge({ auto: true }), 'rejected: This host has no auto-merge')
      assert.strictEqual(yield* reasonOf(fake.merge(repository, at(change, 'old'))), 'rejected: Head branch was modified')
      const draft = fake.addPullRequest({ path: PATH, title: 'Not ready', author: 'you', draft: true })
      assert.strictEqual(yield* reasonOf(fake.merge(repository, draft)), 'rejected: Pull request is in draft state')
      fake.readyByHand(draft.number)
      assert.strictEqual((yield* fake.merge(repository, draft, { method: 'merge' })).state, 'merged')
      assert.strictEqual(yield* reasonOf(fake.merge(repository, draft)), 'rejected: Pull request is not mergeable')
      assert.deepStrictEqual(fake.merged, [{ number: draft.number, how: 'merge', method: 'merge', head: 'head-2' }])
      // A repository that says no way of its own.
      yield* fake.merge({ ...repository, merges: [] }, change)
      assert.isNull(fake.merged[1]?.method)
    }),
  )

  it.effect('lands later where a host takes long, until it lands by hand', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened('bitbucket_cloud')
      fake.landLater()
      assert.strictEqual((yield* fake.merge(repository, change)).state, 'open')
      fake.mergeByHand(change.number)
      assert.strictEqual((yield* fake.change(repository, change.number)).state, 'merged')
    }),
  )

  it.effect('turns auto-merge on where GitHub’s rules still wait, and merges at once where nothing does', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = opened('github', { autoMerge: true, rulesWait: told({ 1: true }) as (of: number) => boolean })
      assert.deepInclude(yield* fake.merge(repository, change, { auto: true }), { state: 'open', autoMerge: true })
      assert.isTrue((yield* fake.change(repository, change.number, { queue: true })).autoMerge)
      assert.isFalse('autoMerge' in (yield* fake.change(repository, change.number)))
      const clean = fake.addPullRequest({ path: PATH, title: 'Clean', author: 'you' })
      assert.strictEqual((yield* fake.merge(repository, clean, { auto: true })).state, 'merged')
      fake.landLater()
      const later = fake.addPullRequest({ path: PATH, title: 'Later', author: 'you' })
      assert.strictEqual((yield* fake.merge(repository, later, { auto: true })).state, 'open')
      assert.deepStrictEqual(
        fake.merged.map(({ how }) => how),
        ['auto', 'merge', 'merge'],
      )
    }),
  )

  it.effect('goes through a queue: in it by a merge or by hand, out of it by the queue, with the commit it judged', () =>
    Effect.gen(function* () {
      for (const product of ['github', 'bitbucket_cloud', 'gitlab', 'bitbucket_dc'] as const) {
        const { fake, repository, change } = opened(product)
        const queued = () => fake.change(repository, change.number, { queue: true })
        assert.isFalse('queued' in (yield* queued()))
        assert.match(yield* reasonOf(fake.enqueue(repository, change)), /There is no merge queue here/)
        fake.mergeQueue()
        assert.deepInclude(yield* queued(), { queued: false, leftQueue: null, queueSha: null })
        fake.enqueueByHand(change.number)
        fake.queueCommit(change.number, 'badcafe', true)
        assert.deepInclude(yield* queued(), { queued: true, queueSha: 'badcafe', queueUnconfirmed: true })
        fake.queueCommit(change.number, 'badcafe')
        assert.isFalse('queueUnconfirmed' in (yield* queued()))
        fake.dequeue(change.number, 'checks')
        assert.deepInclude(yield* queued(), { queued: false, leftQueue: 'checks' })
        yield* fake.mergeWays(repository, 'main')
        const merged = yield* fake.merge(repository, change)
        if (product === 'github' || product === 'bitbucket_cloud') {
          assert.deepInclude(merged, { state: 'open', queued: true })
          fake.mergeByHand(change.number)
        } else assert.strictEqual(merged.state, 'merged')
        assert.isFalse('queued' in (yield* queued()))
        const draft = fake.addPullRequest({ path: PATH, title: 'Not ready', author: 'you', draft: true })
        yield* reasonOf(fake.enqueue(repository, draft))
        fake.readyByHand(draft.number)
        yield* reasonOf(fake.enqueue(repository, at(draft, 'old')))
        if (product !== 'bitbucket_dc') yield* fake.enqueue(repository, draft)
        yield* fake.leaveQueue(repository, draft)
        yield* fake.leaveQueue(repository, draft)
        yield* fake.change(repository, draft.number, { queue: true })
      }
    }),
  )

  it.effect('goes past GitHub’s queue only for one who may, at the head they read', () =>
    Effect.gen(function* () {
      const kept = opened()
      assert.strictEqual(
        yield* reasonOf(kept.fake.mergeWithoutQueue!(kept.repository, kept.change)),
        'forbidden: Queue bypass is not allowed',
      )
      const { fake, repository, change } = opened('github', { canBypassQueue: always(true) })
      fake.mergeQueue()
      assert.strictEqual(yield* reasonOf(fake.mergeWithoutQueue!(repository, at(change, 'old'))), 'rejected: Head branch was modified')
      assert.deepInclude(yield* fake.mergeWithoutQueue!(repository, change), { state: 'merged', queued: false })
      assert.strictEqual(yield* reasonOf(fake.mergeWithoutQueue!(repository, change)), 'rejected: Pull request is not mergeable')
      assert.isFalse('mergeWithoutQueue' in makeFakeService({ product: 'gitlab' }))
    }),
  )

  it.effect('moves the target on, which a branch then hasn’t until it is brought up to date', () =>
    Effect.gen(function* () {
      for (const product of ['github', 'gitlab'] as const) {
        const { fake, repository, change } = opened(product)
        const other = fake.addPullRequest({ path: PATH, title: 'Other', author: 'sam' })
        yield* fake.merge(repository, other)
        assert.strictEqual(fake.branchHeadOf('main'), 'merge-2')
        assert.strictEqual(fake.writeTo('main', ['Meridian', 'API']), 'other-1')
        assert.isFalse(yield* fake.contains(repository, change, 'other-1'))
        assert.isFalse(yield* fake.contains(repository, change, 'nowhere'))
        assert.deepStrictEqual(yield* fake.updateBranch(repository, change, { expectedHead: 'old' }), { outcome: 'moved', head: 'head-1' })
        const updated = yield* fake.updateBranch(repository, change, { expectedHead: 'head-1' })
        assert.deepStrictEqual(updated, { outcome: 'updated', head: 'head-1+other-1' })
        assert.isTrue(yield* fake.contains(repository, change, 'other-1'))
        const now = yield* fake.change(repository, change.number)
        if (fake.madeFrom !== undefined) {
          assert.isTrue(yield* fake.madeFrom(repository, now, 'head-1'))
          assert.isTrue(yield* fake.madeFrom(repository, now, 'head-1', 'other-1'))
          assert.isTrue(yield* fake.madeFrom(repository, now, 'head-1', 'merge-2'))
          assert.isFalse(yield* fake.madeFrom(repository, now, 'head-1', 'nowhere'))
          assert.isFalse(yield* fake.madeFrom(repository, now, 'another'))
        }
        fake.writeTo('main')
        fake.readBackLater()
        const later = yield* fake.updateBranch(repository, now, { expectedHead: 'head-1+other-1' })
        assert.deepStrictEqual(later, { outcome: 'updated', head: product === 'github' ? null : 'head-1+other-1+other-2' })
        assert.deepStrictEqual(fake.updated, [1, 1])
        assert.lengthOf(fake.branchesUpdated, 2)
        assert.strictEqual(fake.pushTo(change.number), 'head-1+other-1+other-2+push-3')
        assert.strictEqual(fake.pushTo(change.number, 'c0ffee1'), 'c0ffee1')
        fake.pushByHand(change.number)
        assert.strictEqual((yield* fake.change(repository, change.number)).headSha, 'c0ffee1-pushed')
        assert.strictEqual(fake.branchHeadOf('next', PATH), 'next-0')
        assert.throws(() => fake.writeTo('main', ['nobody', 'here']), 'No repository nobody/here')
        assert.throws(() => makeFakeService().branchHeadOf('main'), 'No repository ')
        assert.throws(() => fake.pushTo(99), 'No change 99')
        assert.throws(() => fake.fallBehind(99), 'No change 99')
      }
    }),
  )

  it.effect('says who made a commit: the account unless a test says', () =>
    Effect.gen(function* () {
      const { fake, repository } = opened()
      fake.madeAs('badcafe', 'renovate', { bot: true })
      fake.madeAs('c0ffee1', 'you')
      assert.deepInclude(yield* fake.madeBy(repository, 'badcafe'), { login: 'renovate', bot: true })
      assert.deepStrictEqual(yield* fake.madeBy(repository, 'c0ffee1'), yield* fake.madeBy(repository, 'another'))
    }),
  )
})
