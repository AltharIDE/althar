import { ok } from 'node:assert/strict'
import { test } from 'node:test'

import { flick, movedUnevenly, scrolledUnevenly, type Shown, shownTo } from './judder'

const ticks = (every: number, lasts = 1500, from = 3) => Array.from({ length: Math.floor(lasts / every) }, (_, n) => from + n * every)

test('a flick drawn where it is, as late in every frame, is late and even', () => {
  const hand = flick()
  const frames = ticks(1000 / 120).map((at): Shown => ({ at, stands: hand.stands(at - 21) }))
  const { lag, off, unevenMost, missed } = scrolledUnevenly(frames, hand, 1000 / 120)
  ok(Math.abs(lag - 21) < 0.5, `${lag}`)
  ok(off < 0.7 && unevenMost < 0.1 && missed === 0, `${off} ${unevenMost} ${missed}`)
})

test('deltas added as they are heard are uneven at the same count of frames, and a frame missed is seen', () => {
  const hand = flick()
  const every = 1000 / 120
  const heard = (by: number) => hand.deltas.reduce((sum, one) => sum + (one.heard <= by ? one.by : 0), 0)
  // Drawn from what was heard by the tick before the one it is seen at.
  const frames = ticks(every).map((at): Shown => ({ at, stands: heard(at - every) }))
  const raw = scrolledUnevenly(frames, hand, every)
  ok(raw.missed === 0 && raw.uneven > 5, `${raw.uneven}`)
  const { missed } = scrolledUnevenly(
    frames.filter((_, n) => n !== 40),
    hand,
    every,
  )
  ok(missed === 1)
})

test('a page that ends before its flick is judged to its end, and one that doesn’t to the last frame', () => {
  const hand = flick()
  const every = 1000 / 120
  const frames = ticks(every)
    .map((at): Shown => ({ at, stands: hand.stands(at - 21) }))
    // At its end, it is drawn once more, for the next scroll.
    .filter(({ at, stands }) => stands < 310 || at > 500)
  ok(scrolledUnevenly(frames, hand, every).missed > 20)
  ok(scrolledUnevenly(shownTo(frames, 310), hand, every).missed === 0)
  ok(shownTo(frames, Number.POSITIVE_INFINITY).length === frames.length)
})

test('a motion drawn by the clock as each frame happens to begin is uneven by as much, and one drawn for the display is not', () => {
  const every = 1000 / 60
  const late = [0, 5, 1, 0, 4, 9, 0, 2]
  const byClock = ticks(every).map((at, n): Shown => ({ at, stands: at - every + (late[n % late.length] ?? 0) }))
  ok(movedUnevenly(byClock, every).unevenMost >= 8.9)
  const byDisplay = ticks(every).map((at): Shown => ({ at, stands: at }))
  const even = movedUnevenly(byDisplay, every)
  ok(even.unevenMost < 1e-6 && even.offMost < 1e-6 && even.missed === 0)
})
