import { equal, match } from 'node:assert/strict'
import { test } from 'node:test'

import type { Motion } from './case'
import { compareMotion } from './motion'

const moved = (samples: readonly { t: number; opacity: number; dy: number }[]): Motion => ({
  trigger: 'play',
  frame: 16.667,
  settled: true,
  items: [{ part: 'still' }],
  samples: samples.map(({ t, opacity, dy }) => ({ t, nodes: [{ part: 'still', opacity, dx: 0, dy, scale: 1 }] })),
})
const web = moved([
  { t: 0, opacity: 0, dy: 24 },
  { t: 16, opacity: 0.4, dy: 0 },
  { t: 33, opacity: 1, dy: 0 },
])

test("where a thing stands while it is wholly transparent on both sides isn't compared", () => {
  const native = moved([
    { t: 0, opacity: 0, dy: 0 },
    { t: 16, opacity: 0.4, dy: 0 },
    { t: 33, opacity: 1, dy: 0 },
  ])
  equal(compareMotion(web, native, []).length, 0)
})

test('seen on either side, it is', () => {
  const seenOnNative = moved([
    { t: 0, opacity: 0.01, dy: 0 },
    { t: 16, opacity: 0.4, dy: 0 },
    { t: 33, opacity: 1, dy: 0 },
  ])
  match(compareMotion(web, seenOnNative, []).join(), /at 0 ms, part "still": dy 24 → 0/)
  match(compareMotion(seenOnNative, web, []).join(), /at 0 ms, part "still": dy 0 → 24/)
  const late = moved([
    { t: 0, opacity: 0, dy: 0 },
    { t: 16, opacity: 0.4, dy: 6 },
    { t: 33, opacity: 1, dy: 0 },
  ])
  match(compareMotion(web, late, []).join(), /at 16 ms, part "still": dy 0 → 6/)
})
