import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { makeFakeService } from '../../src/testing/fakeService'

/*
 * A push seen by the fake code host while a test runs. The rest of what its changes do is fakeChanges.test.ts's, whose cases
 * the fake in Rust answers too; what changes as one runs isn't kept there, so the Rust one is held to it by its own test
 * (apps/runtime/crates/runtime/src/testing/connectors.rs).
 */

describe('the fake’s pull requests', () => {
  it.effect('keep the checks said of a commit the host was told of before it was pushed', () =>
    Effect.gen(function* () {
      let at = 'c0ffee1'
      const fake = makeFakeService({ pushUrl: () => '/api.git', branchAt: () => at })
      const repository = fake.addRepository(['meridian', 'api'])
      const { number } = fake.addPullRequest({ path: ['meridian', 'api'], title: 'Refunds', author: 'you' })
      yield* fake.change(repository, number)
      fake.pushTo(number, 'c0ffee2')
      at = 'c0ffee2'
      fake.setChecks(number, [{ name: 'verify', state: 'passed' }])
      fake.pushTo(number, 'c0ffee2')
      assert.strictEqual((yield* fake.checks(repository, 'c0ffee2')).length, 1)
    }),
  )

  it.effect('move with each push while open, and stay where they merged', () =>
    Effect.gen(function* () {
      let at = 'c0ffee1'
      const fake = makeFakeService({ pushUrl: () => '/api.git', branchAt: () => at })
      const repository = fake.addRepository(['meridian', 'api'])
      const { number } = fake.addPullRequest({ path: ['meridian', 'api'], title: 'Refunds', author: 'you' })
      const read = yield* fake.change(repository, number)
      assert.strictEqual(read.headSha, 'c0ffee1')
      fake.setChecks(number, [{ name: 'verify', state: 'failed' }])
      assert.strictEqual((yield* fake.checks(repository, 'c0ffee1')).length, 1)
      at = 'c0ffee2'
      assert.strictEqual((yield* fake.checks(repository, 'c0ffee2')).length, 0)
      // Read before the push, its merge is refused; read after, it isn't.
      assert.strictEqual((yield* Effect.flip(fake.merge(repository, read))).message, 'Head branch was modified')
      yield* fake.merge(repository, yield* fake.change(repository, number))
      at = 'c0ffee3'
      assert.strictEqual((yield* fake.change(repository, number)).headSha, 'c0ffee2')
    }),
  )
})
