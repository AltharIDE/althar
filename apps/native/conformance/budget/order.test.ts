import { equal, match, doesNotMatch } from 'node:assert/strict'
import { test } from 'node:test'

import { FIRST, holdsOf, saidOf } from '../../scripts/order/holds'

const all = (listed: number, without: (place: number) => boolean) =>
  new Set(Array.from({ length: listed }, (_, place) => place).filter((place) => !without(place)))

test('a list says how much of it is gone, and of what runs first', () => {
  const holds = holdsOf(
    10_000,
    all(10_000, (place) => place === 3 || place === FIRST - 1 || place === FIRST),
  )
  equal(JSON.stringify(holds), JSON.stringify({ listed: 10_000, gone: 3, goneFirst: 2 }))
  match(saidOf(holds), /3 of 10,000 functions are gone \(0\.0%\), 2 of the 5,000 that run first$/)
  equal(
    holdsOf(
      10,
      all(10, (place) => place > 7),
    ).goneFirst,
    2,
  )
})

test('it warns once more than three in a hundred are gone', () => {
  doesNotMatch(saidOf({ listed: 1_000, gone: 30, goneFirst: 0 }), /WARNING/)
  match(saidOf({ listed: 1_000, gone: 31, goneFirst: 0 }), /WARNING: over 3%/)
})
