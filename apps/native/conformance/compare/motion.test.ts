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

/** Words in a row, each by its name, where it stands and when it is first drawn; all fading in. */
const words = (list: readonly { part: string; x: number; from?: number; opacity?: number }[]): Motion => ({
  trigger: 'play',
  settled: true,
  samples: [0, 16, 33].map((t, at) => ({
    t,
    nodes: list
      .filter(({ from = 0 }) => t >= from)
      .map(({ part, x, opacity }) => ({
        part,
        opacity: opacity ?? at / 2,
        dx: 0,
        dy: 0,
        scale: 1,
        box: { x, y: 0, width: 10 + x / 10, height: 15 },
      })),
  })),
})

test('parts of one name are paired by where they rest, whichever was drawn first', () => {
  const late = words([
    { part: 'word', x: 0 },
    { part: 'word#2', x: 200 },
    { part: 'word#3', x: 100, from: 16 },
  ])
  const inOrder = words([
    { part: 'word', x: 0 },
    { part: 'word#2', x: 100 },
    { part: 'word#3', x: 200 },
  ])
  equal(compareMotion(late, inOrder, []).join('\n'), '')
  equal(compareMotion(inOrder, late, []).join('\n'), '')
})

test('another number of them at rest is a difference, and says which has no pair', () => {
  const two = words([
    { part: 'word', x: 0 },
    { part: 'word#2', x: 200 },
  ])
  const three = words([
    { part: 'word', x: 0 },
    { part: 'word#2', x: 100 },
    { part: 'word#3', x: 200 },
  ])
  match(compareMotion(two, three, []).join('\n'), /2 parts "word" rest on the web and 3 on native: native's "word#2" has no pair/)
  match(compareMotion(three, two, []).join('\n'), /3 parts "word" rest on the web and 2 on native: the web's "word#2" has no pair/)
})

test('one drawn on one side alone is left out only while nobody sees it, and never at rest', () => {
  const both = { part: 'word', x: 0 }
  const seen = words([both, { part: 'tick', x: 50 }])
  const hidden = words([both, { part: 'tick', x: 50, opacity: 0 }])
  const late = words([both, { part: 'tick', x: 50, from: 33 }])
  const none = words([both])
  // At 0 ms it is transparent, at 16 ms it is not.
  const lateness = compareMotion(seen, late, []).join('\n')
  equal(/at 0 ms/.test(lateness), false)
  match(lateness, /at 16 ms, part "tick" is drawn on the web and not on native/)
  const atRest = compareMotion(hidden, none, []).join('\n')
  equal(/at 16 ms/.test(atRest), false)
  match(atRest, /at 33 ms, part "tick" is drawn on the web and not on native/)
  match(compareMotion(none, hidden, []).join('\n'), /at 33 ms, native draws part "tick"/)
})

test('those that rest in one place are told apart by their numbers', () => {
  const [red, green] = ['#ff0000', '#00ff00']
  const coloured = (list: readonly string[]) => {
    const motion = words(list.map((_, at) => ({ part: at === 0 ? 'word' : `word#${at + 1}`, x: 0 })))
    return {
      ...motion,
      samples: motion.samples.map((one) => ({ ...one, nodes: one.nodes.map((node, at) => ({ ...node, color: list[at]! })) })),
    }
  }
  equal(compareMotion(coloured([red, green, red]), coloured([red, green, red]), []).join('\n'), '')
  match(compareMotion(coloured([red, green, red]), coloured([red, red, green]), []).join('\n'), /part "word#2": color/)
})
