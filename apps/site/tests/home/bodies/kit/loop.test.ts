import { describe, expect, it } from 'vite-plus/test'

import { roundOf, shownAt, storyAt } from '../../../../src/home/bodies/kit/loop'

/*
 * A picture's round: what is on screen fades in at the story's start, the
 * story plays through, holds at its end, and fades out, so it starts over
 * unseen. Never blank, never caught moving back.
 */

const STORY = 4000
const HOLD = 500
const ROUND = roundOf(STORY, HOLD)

describe("a picture's round", () => {
  it('is its story, its hold, and a fade either side', () => {
    expect(ROUND).toBe(STORY + HOLD + 320 + 300)
    expect(roundOf(STORY)).toBe(STORY + 1200 + 320 + 300)
  })

  it('stands at the start while it fades in, and at the end while it holds and fades out', () => {
    expect([0, 160, 320].map((t) => storyAt(t, STORY))).toEqual([0, 0, 0])
    expect(storyAt(320 + 1000, STORY)).toBe(1000)
    expect([320 + STORY, ROUND - 1].map((t) => storyAt(t, STORY))).toEqual([STORY, STORY])
  })

  it('shows what is on screen fully only between its fades', () => {
    expect([0, 160, 320].map((t) => shownAt(t, STORY, HOLD))).toEqual([0, 0.5, 1])
    expect(shownAt(320 + STORY + HOLD, STORY, HOLD)).toBe(1)
    expect(shownAt(320 + STORY + HOLD + 150, STORY, HOLD)).toBeCloseTo(0.5)
    expect(shownAt(ROUND + 100, STORY, HOLD)).toBe(0)
  })
})
