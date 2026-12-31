import type { Allowance, Product } from '@althar/connectors'
import { vectors } from '@althar/testing/vectors'
import { Duration } from 'effect'
import { afterAll, describe, it } from 'vitest'

import { listenDue } from '../../../src/workflow/changes/changeRecords'
import { dueRank, namesPull } from '../../../src/workflow/pullRequests/follow'
import { allowedAnHour, capOf, easing, HOUR, LIST_EVERY, listEvery, makeSpending } from '../../../src/workflow/pullRequests/followBudget'

/*
 * What following every open pull request asks of a host and when, and the words that name one, for the Rust to say the
 * same (apps/runtime/crates/workflow/tests/follow.rs).
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/follow.json', import.meta.url))
afterAll(kept)

/** A pace without end, which JSON has no number for. */
const paced = (every: number) => (Number.isFinite(every) ? every : 'never')

const RESET = new Date(HOUR).toISOString()
const ALLOWANCES: ReadonlyArray<Allowance | null> = [
  null,
  { counted: 40 },
  { counted: 0, limit: 15_000, remaining: 15_000 },
  { counted: 0, limit: 0, remaining: 0 },
  { counted: 0, limit: 100 },
  ...[5_000, 2_500, 2_499, 1_500, 750, 250, 249, 0].map((remaining) => ({ counted: 0, limit: 5_000, remaining })),
  { counted: 0, limit: 5_000, remaining: 100, resetAt: RESET },
  { counted: 0, limit: 5_000, remaining: 100, resetAt: 'soon' },
]

describe('what following asks of a host', () => {
  it('is kept to its share', () => {
    for (const product of ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc', 'linear'] satisfies ReadonlyArray<Product>)
      for (const [index, said] of ALLOWANCES.entries()) {
        const allowance = said ?? undefined
        const every = (cost: number, shared: number, now: number) => paced(listEvery({ product, allowance, cost, shared, now }))
        vector(
          `budget: ${product}, ${index}`,
          { product, allowance: said },
          {
            hourly: allowedAnHour(product, allowance),
            cap: capOf(product, allowance),
            easing: [0, HOUR - 1, HOUR].map((now) => paced(easing(allowance, now))),
            every: [every(1, 1, 0), every(31, 1, 0), every(31, 4, 0), every(400, 2, HOUR), every(0, 0, HOUR)],
          },
        )
      }
  })

  it('is counted by the hour', () => {
    const allowance = { counted: 0, limit: 100, remaining: 100 }
    const spent = [
      { on: 'c', cost: 12, at: 1_000 },
      { on: 'c', cost: 8, at: 60_000 },
      { on: 'c', cost: 0, at: 60_000 },
      { on: 'c', cost: -3, at: 60_000 },
    ]
    const asked = [
      { on: 'c', at: 120_000 },
      { on: 'd', at: 120_000 },
      { on: 'c', at: HOUR + 1_000 },
      { on: 'c', at: HOUR + 60_001 },
    ]
    const spending = makeSpending()
    for (const { on, cost, at } of spent) spending.spend(on, cost, at)
    vector(
      'spending',
      { allowance, spent, asked },
      asked.map(({ on, at }) => ({ spent: spending.spentIn(on, at), room: spending.room(on, 'github', allowance, at) })),
    )
  })
})

describe('when one is read', () => {
  it('says how soon', () => {
    const now = 40 * HOUR
    const outcomes = ['passed', 'failed', 'running', null] as const
    const minutes = (many: number) => now - many * 60_000
    let at = 0
    for (const checksOutcome of outcomes)
      for (const headSha of ['a', 'b', null])
        for (const awaitedDue of [null, true, false])
          for (const [polledAt, failedAt, emptySince, ease] of [
            [null, null, null, 1],
            [minutes(6), now - 22 * HOUR, minutes(10), 1],
            [minutes(6), now - 24 * HOUR, minutes(30), 4],
            [minutes(2), now - HOUR, minutes(10), 1],
            [minutes(1), now - HOUR, minutes(10), 1],
            // Read at a time yet to come, by a clock set back since.
            [minutes(-1), now - HOUR, minutes(10), 1],
          ] as const) {
            const row = { headSha, checksSha: 'a', checksOutcome, failedAt: failedAt === null ? null : new Date(failedAt).toISOString() }
            vector(
              `due: ${++at}`,
              { row, awaitedDue, now, polledAt, emptySince, ease, every: LIST_EVERY },
              dueRank({
                row,
                awaitedDue,
                now,
                ease,
                polledAt: polledAt ?? undefined,
                emptySince: emptySince ?? undefined,
                every: LIST_EVERY,
              }),
            )
          }
  })

  it('says whether a turn asks about one listened to', () => {
    const now = 40 * HOUR
    const every = 30_000
    // Asked at a time yet to come, by a clock set back since, it is due.
    for (const polled of [null, -HOUR, -1, 0, 14_999, 15_000, 30_000, 284_999, 285_000, 300_000])
      for (const quiet of [0, 599_999, 600_000]) {
        const input = { now, polledAt: polled === null ? null : now - polled, newsAt: now - quiet, every }
        vector(
          `listen: ${polled}, ${quiet}`,
          input,
          listenDue({ ...input, every: Duration.millis(every), polledAt: input.polledAt ?? undefined }),
        )
      }
  })
})

describe('the words that name a pull request', () => {
  it('are its link, or its repository and number', () => {
    const pull = { url: 'https://github.test/Meridian/api/pull/12/', repository: 'Meridian/api', number: 12 }
    for (const text of [
      'https://github.test/meridian/api/pull/12',
      'HTTPS://GitHub.test/Meridian/API/pull/12/files',
      'https://github.test/meridian/api/pull/123',
      'https://github.test/meridian/api/pull/12a',
      'https://github.test/meridian/api/pull/12é, and pull/123',
      'https://github.test/meridian/api/pull/120 then https://github.test/meridian/api/pull/12.',
      'meridian/api#12',
      'Meridian/API!12.',
      'meridian/api#12a',
      'meridian/api#120',
      'meridian/api#1',
      'meridian/api 12',
      'meridianXapi#12',
      '#12',
      '',
    ])
      vector(`names: ${text}`, { text, pull }, namesPull(text, pull))
  })
})
