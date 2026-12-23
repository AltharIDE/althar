import { describe, expect, it } from 'vite-plus/test'

import { pdfLinks, pdfSpans, type PdfRun } from '../../src/pdf/text'

const measure = { width: (text: string) => text.length * 0.5, ascent: 0.8, descent: 0.2 }
/** A page of 100 by 200 points at 200%, its own units from its bottom. */
const view = { width: 200, height: 400, transform: [2, 0, 0, -2, 0, 400], scale: 2 }
const run = (str: string, more: Partial<PdfRun> = {}): PdfRun => ({
  str,
  dir: 'ltr',
  transform: [10, 0, 0, 10, 20, 150],
  width: 30,
  hasEOL: false,
  ...more,
})

describe("a PDF page's text", () => {
  it('stands where the page paints it', () => {
    const [span] = pdfSpans([run('word')], view, measure)
    // 20 points from its left and 150 from its bottom, in words of 10 points, at 200%.
    expect(span).toMatchObject({ text: 'word', left: 0.2, size: 0.1, dir: 'ltr' })
    expect(span?.top).toBeCloseTo((100 - 20 * ((1.2 + 0.8 - 0.2) / 2)) / 400)
    expect(span?.transform).toBe(`scaleX(${60 / (4 * 0.5 * 20)})`)
  })

  it('is turned as it is on the page, and runs the way its script does', () => {
    const [up, left] = pdfSpans([run('up', { transform: [0, 10, -10, 0, 20, 150] }), run('שלום', { dir: 'rtl' })], view, measure)
    expect(up?.transform).toContain(`rotate(${-Math.PI / 2}rad)`)
    expect(left).toMatchObject({ dir: 'rtl', transform: expect.not.stringContaining('rotate') })
  })

  it('ends its lines where the page does, whether the run that ends one says anything', () => {
    const spans = pdfSpans(
      [run('', { hasEOL: true }), run('one '), run('line', { hasEOL: true }), run('next'), run('', { hasEOL: true })],
      view,
      measure,
    )
    expect(spans.map(({ text, after }) => [text, after])).toEqual([
      ['one ', undefined],
      ['line', 'br'],
      ['next', 'br'],
    ])
  })

  it('leaves out words of no size, which nobody sees', () => {
    expect(pdfSpans([run('hidden', { transform: [0, 0, 0, 0, 20, 150] })], view, measure)).toEqual([])
    expect(pdfSpans([run('odd', { transform: [] })], view, measure)).toEqual([])
  })
})

describe("a PDF page's links", () => {
  const rect = [80, 150, 10, 180]

  it('stand where the page has them, whichever corner is said first', () => {
    const [area] = pdfLinks([{ subtype: 'Link', rect, url: 'mailto:ada@example.com' }], view)
    expect(area).toEqual({ left: 0.1, top: 0.1, width: 0.7, height: 0.15, link: { kind: 'external', url: 'mailto:ada@example.com' } })
  })

  it('are none where nobody can follow them', () => {
    expect(
      pdfLinks(
        [
          { subtype: 'Text', rect, url: 'https://example.com' },
          { subtype: 'Link', url: 'https://example.com' },
          { subtype: 'Link', rect, url: 'ftp://example.com' },
          { subtype: 'Link', rect, dest: null },
          { subtype: 'Link', rect },
        ],
        view,
      ),
    ).toEqual([])
  })
})
