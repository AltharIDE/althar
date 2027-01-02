import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Schema } from 'effect'
import { TestClock } from 'effect/testing'

import { now, Timestamp } from '../../src/values/time'

describe('time', () => {
  it.effect('is read from the Effect clock, in UTC with milliseconds', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* now, '1970-01-01T00:00:00.000Z')
      yield* TestClock.adjust(90_061_001)
      assert.strictEqual(yield* now, '1970-01-02T01:01:01.001Z')
    }),
  )

  it('accepts only UTC with milliseconds', () => {
    const isTimestamp = Schema.is(Timestamp)
    assert.isTrue(isTimestamp('2026-09-28T20:34:23.123Z'))
    assert.isFalse(isTimestamp('2026-09-28T20:34:23Z'))
    assert.isFalse(isTimestamp('2026-09-28T21:34:23.123+01:00'))
    assert.isFalse(isTimestamp('2026-09-28'))
  })
})

/*
 * What timestamps answer, kept for the domain's crate in Rust to answer the same (apps/runtime/crates/domain/tests/time.rs;
 * docs/plans/native/runtime.md, 4c): what `now` writes of the clock's time, or `null` where it fails, as it does
 * outside the years 0 to 9999, which JavaScript writes with six digits and a sign; and which text is a timestamp.
 */

/** Times worth writing: the edges of what a timestamp holds, the day a leap year adds, and a spread between. */
const times = new Set([
  0,
  1,
  -1,
  90_061_001,
  951_782_400_000,
  951_868_799_999,
  1_790_627_663_123,
  4_107_542_399_999,
  -62_167_219_200_000,
  -62_167_219_200_001,
  253_402_300_799_999,
  253_402_300_800_000,
  8_640_000_000_000_000,
  -8_640_000_000_000_000,
  ...Array.from({ length: 24 }, (_, step) => -62_167_219_200_000 + (step + 1) * 13_634_480_000_000 + step * step * 7_919),
])

const texts = [
  '2026-09-28T20:34:23.123Z',
  '0000-01-01T00:00:00.000Z',
  '1969-12-31T23:59:59.999Z',
  '2026-02-30T25:61:61.999Z',
  '2026-09-28T20:34:23Z',
  '2026-09-28T20:34:23.12Z',
  '2026-09-28T20:34:23.1234Z',
  '2026-09-28T21:34:23.123+01:00',
  '2026-09-28 20:34:23.123Z',
  '2026-09-28T20:34:23.123z',
  '2026-09-28T20:34:23.123Z\n',
  ' 2026-09-28T20:34:23.123Z',
  '+010000-01-01T00:00:00.000Z',
  '２026-09-28T20:34:23.123Z',
  '2026-09-28',
  '',
]

describe('time vectors', () => {
  it.effect('keeps what timestamps answer, for the crate in Rust', () =>
    Effect.gen(function* () {
      const kept = vectors(new URL('../../../../apps/runtime/crates/domain/tests/vectors/time.json', import.meta.url))
      for (const millis of times) {
        yield* TestClock.setTime(millis)
        const written = yield* Effect.exit(now)
        kept.vector(`now at ${millis}`, { millis }, Exit.isSuccess(written) ? written.value : null)
      }
      const isTimestamp = Schema.is(Timestamp)
      for (const text of texts) kept.vector(`is ${JSON.stringify(text)}`, { text }, isTimestamp(text))
      kept.kept()
    }),
  )
})
