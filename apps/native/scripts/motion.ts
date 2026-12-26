/*
 * The native kit's motion, held to the web kit's numbers (packages/ui/src/lib/motion): each timing the web's script
 * motion runs (`MOTION`: enter, exit, move, slide), frame by frame as the browser eases it; the move spring itself as
 * `spring.ts` computes it; text paced as `Pacer` paces it, over streams that arrive steadily, in bursts, far ahead and
 * cut short; and where `wordEnd` lets a cut fall. It writes
 *
 * - apps/native/crates/kit/tests/motion/golden.json
 *
 *   bun apps/native/scripts/motion.ts [--check]
 *
 * With `--check` it writes nothing and fails where the golden isn't what it would write. The crate's tests
 * (tests/motion.rs) hold `althar_kit::motion` to it: each curve within 1% of its range at every frame, and the pacing
 * exactly.
 *
 * A curve is eased here as the browser eases it: a `linear()` by its points spaced evenly, a `cubic-bezier()` solved
 * for its x as Chromium's UnitBezier does (Newton's method, then bisection), so the golden is the web's frames, not the
 * native kit's own arithmetic.
 */

import { readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import { MOTION } from '../../../packages/ui/src/lib/motion/motion'
import { Pacer, wordEnd } from '../../../packages/ui/src/lib/motion/pace'
import { spring } from '../../../packages/ui/src/lib/motion/spring'

/** A line of what it did, on standard output. */
const say = (line: string) => process.stdout.write(`${line}\n`)

const root = resolve(import.meta.dir, '../../..')
const golden = join(root, 'apps/native/crates/kit/tests/motion/golden.json')
const check = process.argv.includes('--check')
const FRAME = 1000 / 60

/** CSS `linear(a, b, c…)` with no stops given: its points spaced evenly from 0 to 1. */
const linear = (points: number[]) => (t: number) => {
  if (t <= 0) return points[0]!
  if (t >= 1) return points.at(-1)!
  const at = t * (points.length - 1)
  const i = Math.floor(at)
  return points[i]! + (points[i + 1]! - points[i]!) * (at - i)
}

/** CSS `cubic-bezier(x1, y1, x2, y2)`, as Chromium's UnitBezier solves it. */
const bezier = (x1: number, y1: number, x2: number, y2: number) => {
  const cx = 3 * x1
  const bx = 3 * (x2 - x1) - cx
  const ax = 1 - cx - bx
  const cy = 3 * y1
  const by = 3 * (y2 - y1) - cy
  const ay = 1 - cy - by
  const x = (t: number) => ((ax * t + bx) * t + cx) * t
  const y = (t: number) => ((ay * t + by) * t + cy) * t
  const dx = (t: number) => (3 * ax * t + 2 * bx) * t + cx
  const solve = (target: number) => {
    let t = target
    for (let i = 0; i < 8; i++) {
      const error = x(t) - target
      if (Math.abs(error) < 1e-7) return t
      const slope = dx(t)
      if (Math.abs(slope) < 1e-6) break
      t -= error / slope
    }
    let [low, high] = [0, 1]
    t = target
    while (low < high) {
      const at = x(t)
      if (Math.abs(at - target) < 1e-7) return t
      if (target > at) low = t
      else high = t
      t = (high - low) / 2 + low
      if (high - low < 1e-9) break
    }
    return t
  }
  return (t: number) => (t <= 0 ? 0 : t >= 1 ? 1 : y(solve(t)))
}

const easingOf = (easing: string) => {
  const args = (/\(([^)]*)\)/.exec(easing)?.[1] ?? '').split(',').map((one) => Number(one.trim()))
  if (easing.startsWith('linear(')) return linear(args)
  if (easing.startsWith('cubic-bezier(')) return bezier(args[0]!, args[1]!, args[2]!, args[3]!)
  throw new Error(`an easing the golden doesn't read: ${easing}`)
}

const round = (value: number) => Number(value.toFixed(6))

const timings = Object.fromEntries(
  Object.entries(MOTION).map(([name, timing]) => {
    const ease = easingOf(timing.easing)
    const frames: [number, number][] = []
    for (let ms = 0; ms <= timing.duration + FRAME; ms += FRAME)
      frames.push([round(ms), round(ms >= timing.duration ? 1 : ease(ms / timing.duration))])
    return [name, { duration: timing.duration, easing: timing.easing, frames }]
  }),
)

const springs = {
  move: { response: 0.314, damping: 0.85 },
  slide: { response: 0.262, damping: 0.82 },
}
const springFrames = Object.fromEntries(
  Object.entries(springs).map(([name, { response, damping }]) => {
    const frames: [number, number][] = []
    for (let ms = 0; ms <= 600; ms += FRAME) frames.push([round(ms), spring(ms, response, damping)])
    return [name, { response, damping, frames }]
  }),
)

/* ---- Text paced as it streams in ---------------------------------------------------------------------------------- */

const prose =
  'The runtime streams an answer in bursts: whole copies at most every fifty milliseconds, with the stalls a model has, ' +
  'after which what came meanwhile lands at once. Shown as it lands, it reads as a stutter; paced, it reads as writing. ' +
  'Words such as “naïve” and 🙂 emoji, made of two code units, are never cut in half. '
const text = prose.repeat(4)

/** A stream: when each length of the text had arrived, in ms, and how many frames to draw. */
interface Stream {
  readonly name: string
  readonly start: number
  readonly arrivals: ReadonlyArray<readonly [number, number]>
  readonly frames: number
}

const steady = Array.from({ length: 40 }, (_, i) => [50 * (i + 1), Math.min(text.length, 12 * (i + 1))] as const)
const bursts = [
  [50, 30],
  [100, 60],
  [900, 260],
  [950, 290],
  [1600, 520],
] as const
const streams: Stream[] = [
  { name: 'steady', start: 0, arrivals: steady, frames: 150 },
  { name: 'bursts', start: 0, arrivals: bursts, frames: 160 },
  { name: 'far ahead', start: 20, arrivals: [[16, 700]], frames: 60 },
  {
    name: 'cut short',
    start: 0,
    arrivals: [
      [50, 200],
      [400, 80],
      [450, 120],
    ],
    frames: 60,
  },
]

const paced = streams.map((stream) => {
  const pacer = new Pacer(stream.start)
  let length = stream.start
  let next = 0
  const shown: number[] = []
  for (let frame = 1; frame <= stream.frames; frame++) {
    const now = frame * FRAME
    while (next < stream.arrivals.length && stream.arrivals[next]![0] <= now) {
      const [at, to] = stream.arrivals[next]!
      length = to
      pacer.arrive(length, at)
      next++
    }
    shown.push(pacer.advance(text.slice(0, length), now, FRAME))
  }
  return { ...stream, shown }
})

const words = ['a naïve 🙂 word', 'two  spaces', 'averyveryveryveryverylongwordthatgoesonandon x', '🙂🙂🙂']
const ends = words.map((one) => ({ text: one, ends: Array.from({ length: one.length + 2 }, (_, at) => wordEnd(one, at)) }))

const out = `${JSON.stringify({ frame: FRAME, timings, springs: springFrames, text, paced, words: ends }, null, 1)}\n`

if (check) {
  let was = ''
  try {
    was = readFileSync(golden, 'utf8')
  } catch {}
  if (was !== out) {
    console.error('motion: tests/motion/golden.json isn’t the web’s numbers: run bun apps/native/scripts/motion.ts')
    process.exit(1)
  }
  say('motion: the golden is as written')
} else {
  writeFileSync(golden, out)
  say(`motion: ${Object.keys(timings).length} timings, ${Object.keys(springFrames).length} springs, ${paced.length} streams paced`)
}
