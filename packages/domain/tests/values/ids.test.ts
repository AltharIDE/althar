import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Schema } from 'effect'
import { SecureRandom } from 'effect/crypto'
import { TestClock } from 'effect/testing'

import { type IdKind, Ids, newId, TaskId, RunId } from '../../src/values/ids'
import { WebCrypto } from '../crypto'

describe('ids', () => {
  it.effect('are a prefix, an underscore and 32 hex digits', () =>
    Effect.gen(function* () {
      const task = yield* newId(Ids.task)
      const run = yield* newId(Ids.run)
      assert.match(task, /^task_[0-9a-f]{32}$/)
      assert.match(run, /^run_[0-9a-f]{32}$/)
    }).pipe(Effect.provide(WebCrypto)),
  )

  it.effect('sort in the order they were made', () =>
    Effect.gen(function* () {
      const first = yield* newId(Ids.task)
      yield* TestClock.adjust(1)
      const second = yield* newId(Ids.task)
      yield* TestClock.adjust(60_000)
      const third = yield* newId(Ids.task)
      assert.deepStrictEqual([third, first, second].toSorted(), [first, second, third])
    }).pipe(Effect.provide(WebCrypto)),
  )

  it.effect('are never repeated', () =>
    Effect.gen(function* () {
      const ids = yield* Effect.all(Array.from({ length: 500 }, () => newId(Ids.node)))
      assert.strictEqual(new Set(ids).size, ids.length)
    }).pipe(Effect.provide(WebCrypto)),
  )

  it('reject another kind of id, and anything malformed', () => {
    const isTaskId = Schema.is(TaskId)
    assert.isTrue(isTaskId('task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b'))
    assert.isFalse(isTaskId('run_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b'))
    assert.isFalse(isTaskId('task_0192F0B3C4D57E8F9A0B1C2D3E4F5A6B'))
    assert.isFalse(isTaskId('task_0192f0b3'))
    assert.isFalse(isTaskId('task-0192f0b3c4d57e8f9a0b1c2d3e4f5a6b'))
    assert.isFalse(Schema.is(RunId)('task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b'))
  })

  it('have one prefix per kind', () => {
    const prefixes = Object.values(Ids).map((kind) => kind.prefix)
    assert.strictEqual(new Set(prefixes).size, prefixes.length)
    for (const prefix of prefixes) assert.match(prefix, /^[a-z]{2,5}$/)
  })
})

/*
 * What ids answer, kept for the domain's crate in Rust to answer the same (apps/runtime/crates/domain/tests/ids.rs;
 * docs/plans/native/runtime.md, 4c): every kind with its prefix and brand, which text is an id of a kind, and the ids
 * `newId` makes from seeded bytes as the clock goes forward, stalls, goes back and jumps past what a UUIDv7 holds, with
 * the bytes it drew for each, so the Rust makes each of the same bytes at the same time.
 */

/**
 * Bytes from a seed, the same in the crate (its `SeededRandom`): SplitMix64, each draw taking as many 64-bit outputs as
 * it needs, each written little-endian, and dropping what is left of the last.
 */
const seeded = (seed: bigint) => {
  const mask = (1n << 64n) - 1n
  let state = seed
  const next = () => {
    state = (state + 0x9e3779b97f4a7c15n) & mask
    let z = state
    z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & mask
    z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & mask
    return z ^ (z >> 31n)
  }
  return (size: number) => {
    const bytes = new Uint8Array(size)
    for (let at = 0; at < size; at += 8) {
      const value = next()
      for (let byte = 0; byte < 8 && at + byte < size; byte++) bytes[at + byte] = Number((value >> BigInt(8 * byte)) & 0xffn)
    }
    return bytes
  }
}

const hex = (bytes: Uint8Array) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')

const MAX = 2 ** 48 - 1
const NOW = 1_790_627_663_123
const DAY = 86_400_000

/** Each run of ids: its seed, and each id's time and kind, in order. */
const runs: ReadonlyArray<{ readonly name: string; readonly seed: number; readonly steps: ReadonlyArray<readonly [number, IdKind]> }> = [
  {
    name: 'from the epoch',
    seed: 1,
    steps: [
      [0, 'task'],
      [0, 'task'],
      [1, 'run'],
      [1, 'run'],
      [1, 'workspace'],
      [NOW, 'task'],
      [NOW, 'nodeAttempt'],
      // A millisecond back, and a minute: the last time is kept, and counted on.
      [NOW - 1, 'task'],
      [NOW - 60_000, 'task'],
      [NOW + 1, 'run'],
      [NOW + DAY, 'task'],
      // Before the epoch, after ids were made: kept where they were.
      [-5, 'task'],
      [NOW + DAY, 'folder'],
      [MAX - 1, 'task'],
      [MAX, 'task'],
      // Past what a UUIDv7 holds: its latest, and counted on there, whatever the clock says after.
      [MAX + 10, 'task'],
      [2 ** 53 - 1, 'task'],
      [NOW, 'task'],
    ],
  },
  {
    name: 'from before the epoch',
    seed: 2026,
    steps: [
      [-1_000, 'task'],
      [-1, 'task'],
      [0, 'task'],
      [1, 'task'],
      [NOW, 'command'],
      [NOW + 1, 'command'],
      [NOW + 1, 'command'],
    ],
  },
]

/** Text that is an id of a kind with `prefix`, and text that is nearly one. */
const texts = (prefix: string) => {
  const digits = '0192f0b3c4d57e8f9a0b1c2d3e4f5a6b'
  return [
    ...new Set([
      `${prefix}_${digits}`,
      `${prefix}_${digits.toUpperCase()}`,
      `${prefix}_0192F0b3c4d57e8f9a0b1c2d3e4f5a6b`,
      `${prefix}_${digits.slice(1)}`,
      `${prefix}_${digits}0`,
      `${prefix}_${digits.slice(1)}g`,
      `${prefix}-${digits}`,
      `${prefix}__${digits.slice(1)}`,
      `${prefix}s_${digits}`,
      `x${prefix}_${digits}`,
      `${prefix}_${digits}\n`,
      ` ${prefix}_${digits}`,
      `${prefix}_${digits.slice(0, 31)}\uff10`,
      `${prefix}_`,
      prefix,
      '',
      `run_${digits}`,
      `home_${digits}`,
    ]),
  ]
}

describe('id vectors', () => {
  it.effect('keeps what ids answer, for the crate in Rust', () =>
    Effect.gen(function* () {
      const kept = vectors(new URL('../../../../apps/runtime/crates/domain/tests/vectors/ids.json', import.meta.url))
      kept.vector(
        'Ids',
        {},
        Object.entries(Ids).map(([key, kind]) => [key, kind.prefix, kind.schema.identifier]),
      )
      for (const key of ['task', 'run', 'workspace', 'folder', 'externalLink'] as const) {
        const is = Schema.is(Ids[key].schema)
        for (const text of texts(Ids[key].prefix)) kept.vector(`is ${key}: ${JSON.stringify(text)}`, { kind: key, text }, is(text))
      }
      for (const run of runs) {
        const draw = seeded(BigInt(run.seed))
        let drawn = new Uint8Array()
        // A fresh array each time, as SecureRandom.make asks: the UUID is written over the one it is given.
        const random = SecureRandom.make((size) => {
          drawn = draw(size)
          return Uint8Array.from(drawn)
        })
        for (const [step, [millis, kind]] of run.steps.entries()) {
          yield* TestClock.setTime(millis)
          // Any kind's, typed as one: newId is generic in its schema, which a union of them isn't.
          const definition = Ids[kind] as unknown as typeof Ids.task
          const id = yield* newId(definition).pipe(Effect.provideService(SecureRandom.SecureRandom, random))
          kept.vector(`newId ${run.name} ${step}`, { seed: run.seed, step, millis, kind, random: hex(drawn) }, id)
        }
      }
      kept.kept()
    }),
  )
})
