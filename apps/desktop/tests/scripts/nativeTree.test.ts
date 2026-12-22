import { describe, expect, it } from 'vitest'

import { inReadingOrder, type Line, saidOf } from '../../e2e/driver/nativeTree'

/*
 * What the specs' driver reads of the native window: its text comes line by line as it was painted, a sentence's own words
 * before what is set among them.
 */

const line = (text: string, x: number, y: number, width: number): Line => ({
  text,
  bounds: { x, y, width, height: 20 },
  visible: true,
})
const read = (lines: ReadonlyArray<Line>) => inReadingOrder(lines).map((one) => one.text)

describe('the order the native window’s text is read in', () => {
  it('puts what is set among a sentence’s words where it stands, on each of its rows', () => {
    const words = [line('A finished task pushes', 0, 0, 150), line(', named', 260, 0, 50), line('for its issue.', 0, 24, 90)]
    const picks = [line('its branch alone', 158, 1, 98), line('althar/login', 316, 1, 80)]
    expect(read([...words, ...picks])).toEqual(['A finished task pushes', 'its branch alone', ', named', 'althar/login', 'for its issue.'])
  })

  it('leaves columns as they were painted, one read to its foot before the next', () => {
    const lines = [line('Name', 0, 0, 40), line('Fix login', 0, 24, 70), line('When', 300, 0, 40), line('1m ago', 300, 24, 50)]
    expect(read(lines)).toEqual(['Name', 'Fix login', 'When', '1m ago'])
  })
})

describe('a line with a link set among its words', () => {
  it('is read with it, where it stands', () => {
    const words: Line = {
      ...line('Done: retries three times, then .', 0, 0, 300),
      runs: [
        { text: 'Done:', bounds: { x: 0, y: 0, width: 40, height: 20 } },
        { text: 'retries three times, then', bounds: { x: 100, y: 0, width: 150, height: 20 } },
        { text: '.', bounds: { x: 295, y: 0, width: 5, height: 20 } },
      ],
    }
    const texts = [words, line('retry.ts', 45, 1, 50), line('stops', 255, 1, 38), line('retry.ts', 45, 40, 50)]
    expect(saidOf({ texts }, words)).toBe('Done: retry.ts retries three times, then stops.')
  })
})
