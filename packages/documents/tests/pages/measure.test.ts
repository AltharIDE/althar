import { afterEach, expect, it, vi } from 'vite-plus/test'

import { baselineOf, layerMeasure, spanOver, type PaintedRun } from '../../src/pages/measure'
import { LINE_HEIGHT } from '../../src/pages/pages'

const page = { width: 200, height: 400 }
const half = { width: (text: string) => text.length * 0.5, ascent: 0.9, descent: 0.3 }
const run: PaintedRun = { text: 'word', x: 20, baseline: 100, width: 60, size: 10, angle: 0, dir: 'ltr' }

afterEach(() => {
  vi.unstubAllGlobals()
})

it('stretches the text to the width painted, and sets it on the same baseline', () => {
  const span = spanOver(run, page, half)
  // Four letters of half an em at 10 pixels are 20 wide, and were painted 60 wide.
  expect(span).toEqual({
    text: 'word',
    left: 0.1,
    top: (100 - 10 * baselineOf(half)) / 400,
    size: 0.05,
    transform: 'scaleX(3)',
    dir: 'ltr',
  })
  expect(baselineOf(half)).toBeCloseTo((LINE_HEIGHT + 0.9 - 0.3) / 2)
})

it('leaves as it is what has no width to stretch to or from', () => {
  expect(spanOver({ ...run, width: 0 }, page, half).transform).toBe('scaleX(1)')
  expect(spanOver({ ...run, text: '' }, page, half).transform).toBe('scaleX(1)')
})

it('turns text about where its baseline starts', () => {
  const above = baselineOf(half)
  expect(spanOver({ ...run, angle: 1.5, dir: 'rtl' }, page, half)).toMatchObject({
    transform: `translateY(${above}em) rotate(1.5rad) translateY(${-above}em) scaleX(3)`,
    dir: 'rtl',
  })
})

it('measures at any size alike, wider text wider', () => {
  const measure = layerMeasure()!
  expect(measure.width('')).toBe(0)
  expect(measure.width('WW')).toBeCloseTo(measure.width('W') * 2, 1)
  expect(measure.ascent).toBeGreaterThan(measure.descent)
  expect(measure.ascent).toBeLessThan(2)
})

it('measures nothing where there is no canvas to', () => {
  vi.stubGlobal(
    'OffscreenCanvas',
    class {
      getContext() {
        return null
      }
    },
  )
  expect(layerMeasure()).toBeUndefined()
})
