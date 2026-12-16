import { describe, expect, it } from 'vitest'

import {
  drawMarks,
  drawn,
  headOf,
  type Mark,
  type MarkContext,
  noteLines,
  nudged,
  placedAt,
  notesText,
  pinNumber,
  pinsOf,
  unitOf,
  within,
  withNotes,
} from '../../../src/composer/MarkUp/marks'

/*
 * What is drawn on an image, as data: pins numbered in the order they were made, their notes said as text in that
 * order, and the marks kept inside the image they are drawn on.
 */

const pin = (id: string, note = '', x = 0.5, y = 0.5): Mark => ({ id, kind: 'pin', x, y, note })
const box: Mark = { id: 'box', kind: 'box', x: 0.1, y: 0.1, width: 0.3, height: 0.2 }
const arrow: Mark = { id: 'arrow', kind: 'arrow', x: 0.2, y: 0.2, toX: 0.6, toY: 0.6 }

describe('pins', () => {
  it('are numbered from 1 in the order they were made, whatever else is drawn between them', () => {
    const marks = [pin('a'), box, pin('b'), arrow, pin('c')]
    expect(pinsOf(marks).map((one) => one.id)).toEqual(['a', 'b', 'c'])
    expect([pinNumber(marks, 'a'), pinNumber(marks, 'b'), pinNumber(marks, 'c')]).toEqual([1, 2, 3])
    // A box isn't a pin.
    expect(pinNumber(marks, 'box')).toBe(0)
  })

  it('are renumbered when one is taken off, so the numbers in the picture and the words still match', () => {
    const marks = [pin('a', 'first'), pin('b', 'second'), pin('c', 'third')]
    expect(noteLines(marks.filter((one) => one.id !== 'a'))).toEqual(['1: second', '2: third'])
  })
})

describe('notes', () => {
  it('say each pin’s note under its number, in pin order, and nothing of a pin with none', () => {
    expect(noteLines([pin('a', 'this padding should be 16px'), pin('b'), pin('c', '  make 2 match 1  ')])).toEqual([
      '1: this padding should be 16px',
      '3: make 2 match 1',
    ])
  })

  it('are one line each, whatever the note held', () => {
    expect(noteLines([pin('a', 'one\n  two')])).toEqual(['1: one two'])
    // Each line is trimmed, blank ones go, spaces inside a line stay, and a long run of whitespace costs no more than its length.
    expect(noteLines([pin('a', ' one  x \r\n\n \t \n two\r three ')])).toEqual(['1: one  x two three'])
    const long = ' '.repeat(200_000)
    expect(noteLines([pin('a', `a${long}b`)])).toEqual([`1: a${long}b`])
  })

  it('are the plain `1: …` lines where one image is marked, and say whose they are where several are', () => {
    const one = [{ marks: [pin('a', 'a note')] }, { marks: [] }]
    expect(notesText(one)).toBe('1: a note')
    const two = [{ marks: [pin('a', 'a note')] }, { marks: [box] }, { marks: [pin('b'), pin('c', 'other')] }]
    expect(notesText(two)).toBe('Image 1, 1: a note\nImage 3, 2: other')
    // Pins with no note in a second image still make its numbers its own.
    expect(notesText([{ marks: [pin('a', 'a note')] }, { marks: [pin('b')] }])).toBe('Image 1, 1: a note')
  })

  it('are nothing where no pin has a note', () => {
    expect(notesText([{ marks: [pin('a'), box] }])).toBe('')
    expect(notesText([])).toBe('')
  })

  it('go under the person’s words, a blank line between, or alone where they wrote none', () => {
    expect(withNotes('Make 2 match 1.  ', '1: a\n2: b')).toBe('Make 2 match 1.\n\n1: a\n2: b')
    expect(withNotes('  ', '1: a')).toBe('1: a')
    expect(withNotes('Words', '')).toBe('Words')
  })
})

describe('marks', () => {
  it('count as drawn only where they have a size: a box or an arrow only pressed is nothing', () => {
    expect(drawn(pin('a'))).toBe(true)
    expect(drawn({ ...box, width: 0.002 })).toBe(false)
    expect(drawn({ ...arrow, toX: arrow.x, toY: arrow.y })).toBe(false)
    expect(drawn(box)).toBe(true)
    expect(drawn(arrow)).toBe(true)
  })

  it('stay inside the image', () => {
    expect(within(pin('a', '', -0.2, 1.4))).toMatchObject({ x: 0, y: 1 })
    expect(within({ ...box, x: 0.8, y: -0.1, width: 0.5, height: 0.3 })).toMatchObject({
      x: 0.8,
      y: 0,
      width: expect.closeTo(0.2),
      height: expect.closeTo(0.2),
    })
    expect(within({ ...arrow, toX: 2, toY: -1 })).toMatchObject({ toX: 1, toY: 0 })
  })

  it('grow with the image, from a unit of one pixel up to a 900-pixel image', () => {
    expect(unitOf(300, 200)).toBe(1)
    expect(unitOf(900, 400)).toBe(1)
    expect(unitOf(1800, 900)).toBe(2)
  })

  it('have an arrow’s head at its end, pointing away from its tail', () => {
    const [tip, left, right] = headOf({ x: 0, y: 0 }, { x: 100, y: 0 }, 1)
    expect(tip).toEqual({ x: 100, y: 0 })
    expect(left!.x).toBeLessThan(100)
    expect(right!.x).toBeLessThan(100)
    expect(left!.y).toBeCloseTo(-right!.y)
  })
})

/** A canvas's context that says what it was asked to draw. */
const recording = () => {
  const calls: string[] = []
  const context = new Proxy(
    {
      fillStyle: '',
      strokeStyle: '',
      lineWidth: 0,
      lineJoin: 'miter',
      lineCap: 'butt',
      font: '',
      textAlign: 'start',
      textBaseline: 'alphabetic',
    },
    {
      get: (target, name: string) =>
        name in target
          ? (target as Record<string, unknown>)[name]
          : (...args: unknown[]) =>
              calls.push(`${name}(${args.map((arg) => (typeof arg === 'number' ? Math.round(arg) : arg)).join(',')})`),
      set: (target, name: string, value) => {
        ;(target as Record<string, unknown>)[name] = value
        return true
      },
    },
  )
  return { context: context as unknown as MarkContext, calls }
}

describe('drawing marks into the pixels', () => {
  it('draws each pin’s number by its place among the pins, over the lines', () => {
    const { context, calls } = recording()
    drawMarks(context, 1000, 500, [pin('a', '', 0.1, 0.2), box, pin('b', '', 0.9, 0.8)])
    expect(calls).toContain('rect(100,50,300,100)')
    expect(calls.filter((call) => call.startsWith('fillText'))).toEqual(['fillText(1,100,101)', 'fillText(2,900,401)'])
    // The box is drawn before the numbers, so no line strikes through one.
    expect(calls.findIndex((call) => call.startsWith('rect'))).toBeLessThan(calls.findIndex((call) => call.startsWith('fillText')))
  })

  it('draws an arrow as a line and its head', () => {
    const { context, calls } = recording()
    drawMarks(context, 1000, 1000, [arrow])
    expect(calls).toContain('moveTo(200,200)')
    expect(calls).toContain('lineTo(600,600)')
    expect(calls).toContain('closePath()')
  })

  it('draws nothing for no marks', () => {
    const { context, calls } = recording()
    drawMarks(context, 100, 100, [])
    expect(calls).toEqual([])
  })
})

describe('marks by the keyboard', () => {
  it('places each tool’s mark in the middle, in a form that is drawn', () => {
    for (const tool of ['pin', 'box', 'arrow'] as const) expect(drawn(placedAt(tool, 'x'))).toBe(true)
  })

  it('moves a mark by a step and keeps it in the image, its size and shape as they were', () => {
    expect(nudged({ id: 'p', kind: 'pin', x: 0.995, y: 0.5, note: '' }, 0.01, 0.01)).toMatchObject({ x: 1, y: 0.51 })
    expect(nudged({ id: 'b', kind: 'box', x: 0.7, y: 0.1, width: 0.3, height: 0.2 }, 0.05, -0.2)).toMatchObject({
      x: 0.7,
      y: 0,
      width: 0.3,
      height: 0.2,
    })
    expect(nudged({ id: 'a', kind: 'arrow', x: 0.9, y: 0.2, toX: 1, toY: 0.4 }, 0.05, 0.05)).toMatchObject({
      x: 0.9,
      y: 0.25,
      toX: 1,
      toY: 0.45,
    })
  })

  it('resizes a box and moves an arrow’s head, with the rest where it was and a box no smaller than it can be drawn', () => {
    const box = { id: 'b', kind: 'box', x: 0.1, y: 0.1, width: 0.02, height: 0.2 } as const
    expect(nudged(box, 0.05, 0, true)).toMatchObject({ x: 0.1, width: 0.07, height: 0.2 })
    expect(nudged(box, -0.05, -0.5, true)).toMatchObject({ width: 0.01, height: 0.01 })
    expect(nudged({ id: 'a', kind: 'arrow', x: 0.2, y: 0.2, toX: 0.5, toY: 0.5 }, 0.1, 0, true)).toMatchObject({
      x: 0.2,
      y: 0.2,
      toX: 0.6,
      toY: 0.5,
    })
  })
})
