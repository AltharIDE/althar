import { expect, test } from 'vitest'

import { spots } from '../../../native/conformance/compare/pixels'
import type { Picture } from '../../../native/conformance/compare/png'

type Ink = readonly [number, number, number]

const paper: Ink = [244, 242, 236]
const ink: Ink = [20, 20, 23]
const grey: Ink = [99, 99, 107]

/** A frame of paper with `draw` on it, which says how much of which ink a pixel has. */
const frame = (draw: (x: number, y: number) => readonly [Ink, number] | undefined, size = 100): Picture => {
  const data = new Uint8Array(size * size * 4)
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const [colour, share] = draw(x, y) ?? [paper, 1]
      data.set([...colour.map((channel, at) => Math.round(channel * share + paper[at]! * (1 - share))), 255], (y * size + x) * 4)
    }
  }
  return { width: size, height: size, data }
}

/** Twelve stems of words, each a pixel and a half wide, from `left` on, as a rasteriser covers each pixel. */
const words =
  (left: number, top: number, colour: Ink) =>
  (x: number, y: number): readonly [Ink, number] | undefined => {
    const stem = left + 5 * Math.round((x - left) / 5)
    if (y < top || y >= top + 9 || stem < left || stem >= left + 60) return undefined
    return [colour, Math.max(0, Math.min(x + 1, stem + 1.5) - Math.max(x, stem))]
  }

test('words a pixel off, or a part of one, are no spot, and in another ink they are', () => {
  const web = frame(words(20, 40, ink))
  for (const [left, top] of [
    [21, 40],
    [20.4, 41],
    [18, 38],
  ] as const) {
    expect(spots(web, frame(words(left, top, ink)), 1)).toEqual([])
  }
  const [spot, ...others] = spots(web, frame(words(20, 40, grey)), 1)
  expect(others).toEqual([])
  expect(spot!.left).toBeLessThanOrEqual(20)
  expect(spot!.right).toBeGreaterThanOrEqual(75)
})

/** A box's ring, `width` px wide. */
const ring =
  (left: number, width: number) =>
  (x: number, y: number): readonly [Ink, number] | undefined => {
    const edge = Math.min(x - left, left + 39 - x, y - 30, 69 - y)
    return edge >= 0 && edge < width ? [[122, 63, 240], 1] : undefined
  }

test('a ring a pixel off is no spot, and one that is not drawn is', () => {
  const web = frame(ring(30, 2))
  expect(spots(web, frame(ring(31, 2)), 1)).toEqual([])
  const missing = spots(
    web,
    frame(() => undefined),
    1,
  )
  expect(missing).toHaveLength(1)
  expect(missing[0]!.web[2]).toBeGreaterThan(missing[0]!.native[2] - 1)
  expect(missing[0]!.apart).toBeGreaterThan(8)
  // Drawn where the web draws none is as strong.
  expect(
    spots(
      frame(() => undefined),
      web,
      1,
    ),
  ).toHaveLength(1)
})

test('two apart are two, the strongest first, and one not looked at is none', () => {
  const dot = (x: number, y: number, at: number, colour: Ink): readonly [Ink, number] | undefined =>
    Math.abs(x - at) < 5 && Math.abs(y - 50) < 5 ? [colour, 1] : undefined
  const web = frame((x, y) => dot(x, y, 20, grey) ?? dot(x, y, 80, ink))
  const native = frame(() => undefined)
  const [strong, weak, ...others] = spots(web, native, 1)
  expect(others).toEqual([])
  expect(strong!.left).toBeGreaterThan(50)
  expect(weak!.right).toBeLessThan(50)
  expect(spots(web, native, 1, (left) => left > 50)).toHaveLength(1)
})
