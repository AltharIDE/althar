import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { makeFakeService } from '../held'

/* What a test tells the fake of a pull request, a commit or an issue, it says as a host would: listing, reading and its checks. */

const github = () => {
  const fake = makeFakeService({ product: 'github' })
  const repository = fake.addRepository(['meridian', 'api'])
  const change = fake.addPullRequest({ path: ['meridian', 'api'], title: 'Rate-limit refunds', author: 'sam' })
  return { fake, repository, change }
}

describe('the fake service', () => {
  it.effect('says a pull request conflicts once told, in its listing and as it reads it, and stops when told it no longer knows', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = github()
      const listed = () => Effect.map(fake.listChanges(repository, { state: 'open', limit: 5 }), (list) => list.changes[0])
      assert.isFalse('conflicts' in ((yield* listed()) ?? {}))
      const before = (yield* fake.change(repository, change.number)).updatedAt
      fake.conflict(change.number, true)
      assert.isTrue((yield* listed())?.conflicts)
      assert.isTrue((yield* fake.change(repository, change.number)).conflicts)
      // As GitHub: its time of change stays.
      assert.strictEqual((yield* fake.change(repository, change.number)).updatedAt, before)
      fake.conflict(change.number, false)
      assert.isFalse((yield* listed())?.conflicts)
      fake.conflict(change.number, undefined)
      assert.isFalse('conflicts' in ((yield* listed()) ?? {}))
      // A closed one says nothing of it.
      fake.conflict(change.number, true)
      fake.close(change.number)
      const [closed] = (yield* fake.listChanges(repository, { state: 'closed', limit: 5 })).changes
      assert.isFalse('conflicts' in (closed ?? {}))
      // It says when it closed.
      assert.strictEqual(closed?.endedAt, closed?.updatedAt)
    }),
  )

  it.effect('says how a commit’s checks stand once told: a pull request’s head, in its listing too, and a branch’s', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = github()
      fake.setChecks(change.number, [{ name: 'test', state: 'passed' }])
      const head = change.headSha ?? ''
      fake.checksAt(head, 'failed')
      const [listed] = (yield* fake.listChanges(repository, { state: 'open', limit: 5 })).changes
      assert.strictEqual(listed?.checks, 'failed')
      assert.deepStrictEqual(
        (yield* fake.checks(repository, head)).map((check) => [check.name, check.state]),
        [['ci', 'failed']],
      )
      // The default branch's head, moved on by someone else.
      const moved = fake.writeTo('main')
      assert.strictEqual(yield* fake.branchHead(repository, 'main'), moved)
      assert.deepStrictEqual(yield* fake.checks(repository, moved), [])
      fake.checksAt(moved, 'running')
      assert.strictEqual((yield* fake.checks(repository, moved))[0]?.state, 'running')
      fake.checksAt(moved, 'passed')
      assert.strictEqual((yield* fake.checks(repository, moved))[0]?.state, 'passed')
    }),
  )

  it.effect('lists where a pull request’s reviews leave it as told, over its verdicts, and from its verdicts again once told nothing', () =>
    Effect.gen(function* () {
      const { fake, repository, change } = github()
      const decision = () =>
        Effect.map(fake.listChanges(repository, { state: 'open', limit: 5 }), (list) => list.changes[0]?.reviewDecision)
      fake.reviewAs(change.number, 'ana', 'approved')
      assert.strictEqual(yield* decision(), 'approved')
      fake.decide(change.number, 'review_required')
      assert.strictEqual(yield* decision(), 'review_required')
      fake.decide(change.number, null)
      assert.isNull(yield* decision())
      fake.decide(change.number, undefined)
      assert.strictEqual(yield* decision(), 'approved')
    }),
  )

  it.effect('says when an issue was made: as it was added, unless the test says, and as it was filed', () =>
    Effect.gen(function* () {
      const fake = makeFakeService({ product: 'linear' })
      fake.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
      const added = fake.addIssue({ ref: 'MER-1', title: 'Refunds skip the rate limit' })
      assert.strictEqual(added.createdAt, added.updatedAt)
      const old = fake.addIssue({ ref: 'MER-2', title: 'Checkout gives up', with: { createdAt: '2026-09-01T08:00:00.000Z' } })
      assert.strictEqual(old.createdAt, '2026-09-01T08:00:00.000Z')
      assert.strictEqual((yield* fake.issue('MER-2')).createdAt, '2026-09-01T08:00:00.000Z')
      const filed = yield* fake.create('team-1', { title: 'A new one', body: '', labels: [] })
      assert.isString(filed.createdAt)
      // Changed, it was still made when it was.
      const changed = yield* fake.update(filed, { title: 'Renamed' })
      assert.strictEqual(changed.createdAt, filed.createdAt)
      assert.notStrictEqual(changed.updatedAt, filed.updatedAt)
    }),
  )
})
