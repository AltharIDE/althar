import type { PositionedTextRun, SlidePrimitive, TextBoxPrimitive, TextLinkTarget } from '@betteroffice/pptx'
import { describe, expect, it } from 'vite-plus/test'

import { slideSpans } from '../../src/slides/text'

const run = (text: string, start: number, more: Partial<PositionedTextRun> = {}): PositionedTextRun => ({
  text,
  start,
  end: start + text.length,
  x: 100,
  width: text.length * 10,
  fontId: 0,
  fontFamily: 'Arial',
  fontSizePx: 20,
  bold: false,
  italic: false,
  underline: false,
  color: '#000000',
  glyphs: [],
  ...more,
})

type Paragraph = {
  readonly text: string
  readonly links?: ReadonlyArray<{ readonly start: number; readonly end: number; readonly target: TextLinkTarget }>
}

const box = (paragraphs: ReadonlyArray<Paragraph>, lines: ReadonlyArray<ReadonlyArray<PositionedTextRun>>) =>
  ({
    kind: 'textBox',
    x: 100,
    y: 100,
    w: 200,
    h: 100,
    paragraphs: paragraphs.map(({ text, links }) => ({ align: 'left', level: 0, runs: [{ text }], links })),
    lines: lines.map((runs, index) => ({ x: 100, y: 100 + index * 30, baseline: 120 + index * 30, runs })),
  }) as unknown as TextBoxPrimitive

const spansOf = (...primitives: ReadonlyArray<SlidePrimitive>) =>
  slideSpans({ width: 1000, height: 500, primitives } as Parameters<typeof slideSpans>[0], { width: () => 1, ascent: 0.8, descent: 0.2 })

describe('a slide’s words', () => {
  it('lead where the run they are in does, in whichever paragraph', () => {
    const address = { kind: 'url', href: 'https://example.com/a' } as unknown as TextLinkTarget
    const spans = spansOf(
      box(
        [
          { text: 'One two', links: [{ start: 4, end: 7, target: { kind: 'slide', index: 2 } as unknown as TextLinkTarget }] },
          { text: 'Three', links: [{ start: 0, end: 5, target: address }] },
          { text: 'Next', links: [{ start: 0, end: 4, target: { kind: 'jump', jump: 'next' } as unknown as TextLinkTarget }] },
        ],
        [[run('One ', 0), run('two', 4)], [run('Three', 8)], [run('Next', 14)]],
      ),
    )
    expect(spans.map(({ text, link, after }) => [text, link, after])).toEqual([
      ['One ', undefined, undefined],
      ['two', { kind: 'internal', bookmark: '2' }, 'br'],
      ['Three', { kind: 'external', url: 'https://example.com/a' }, 'br'],
      // A step of a show goes nowhere where the slides are scrolled.
      ['Next', undefined, 'br'],
    ])
  })

  it('stand where they are raised to, and none is there for a run with no words', () => {
    const [level, raised] = spansOf(box([{ text: 'x2' }], [[run('x', 0), run('', 1), run('2', 1, { baselineOffsetPx: -10 })]]))
    expect((level?.top ?? 0) - (raised?.top ?? 0)).toBeCloseTo(10 / 500)
  })

  it('are those of what is in a table or a chart, and none of a shape', () => {
    const inside = (kind: string, text: string) => ({ kind, primitives: [box([{ text }], [[run(text, 0)]])] }) as unknown as SlidePrimitive
    expect(spansOf(inside('table', 'Cell'), { kind: 'shape' } as SlidePrimitive, inside('chart', 'Bar')).map(({ text }) => text)).toEqual([
      'Cell',
      'Bar',
    ])
  })
})
