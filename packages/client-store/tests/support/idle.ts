import { Effect } from 'effect'
import { TestClock } from 'effect/testing'

import type { CollectionKey } from '@althar/contracts'

import { GATHER, type Sync } from '../../src'
import type { FakeWorkspace } from '../../src/testing'

/**
 * Waits on the test's clock until the store is current with what the workspace sent: every watch has taken what it was
 * sent, and no read is gathered or under way. A gather waits its moment out on the clock, which this moves on by that
 * moment alone, so a test's other waits stay its own.
 */
export const idle = (sync: Sync, fake: FakeWorkspace) =>
  Effect.gen(function* () {
    let quiet = 0
    for (let round = 0; round < 2_000 && quiet < 8; round += 1) {
      yield* Effect.yieldNow
      const busy = sync.busy()
      if (busy.gathering) {
        quiet = 0
        yield* TestClock.adjust(GATHER)
        continue
      }
      quiet = !busy.reading && fake.drained() ? quiet + 1 : 0
    }
    if (quiet < 8) return yield* Effect.die(new Error('The store never settled'))
  })

/** The workspace sends what changed, and the store takes it. */
export const delivered = (sync: Sync, fake: FakeWorkspace) =>
  Effect.gen(function* () {
    fake.deliver()
    yield* idle(sync, fake)
  })

/** A screen holds a collection, and the store reads what it lacks: its read waits out the moment on the test's clock. */
export const held = (sync: Sync, fake: FakeWorkspace, key: CollectionKey) =>
  Effect.gen(function* () {
    yield* Effect.forkChild(sync.hold(key))
    yield* idle(sync, fake)
  })
