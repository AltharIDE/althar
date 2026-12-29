// The wrapped text box paragraphs are T3 Code's own test of this code (MIT): credits/t3code.txt.
import type { DisplayPage, DisplayPrimitive, GlyphRunPrimitive, TextRunPrimitive } from '@betteroffice/docx/layout/render'
import { describe, expect, it, vi } from 'vite-plus/test'

import { pageText, positionTarget } from '../../src/word/text'

const measure = { width: (text: string) => text.length * 0.5, ascent: 0.8, descent: 0.2 }

/** Words at 16 pixels, eight pixels a letter, on a line 20 pixels under the last. */
const run = (text: string, more: Partial<TextRunPrimitive> = {}): TextRunPrimitive => ({
  kind: 'text',
  text,
  x: 0,
  baselineY: 20 + (more.lineIndex ?? 0) * 20,
  width: text.length * 8,
  font: '16px Arial',
  color: '#000',
  blockKey: 'p1',
  lineIndex: 0,
  ...more,
})
/** Words at a place in the document, right after what is before it on the line. */
const placed = (text: string, start: number, more: Partial<TextRunPrimitive> = {}) =>
  run(text, { docStart: start, docEnd: start + text.length, x: start * 8, ...more })

const page = (primitives: ReadonlyArray<DisplayPrimitive>, more: Partial<DisplayPage> = {}): DisplayPage => ({
  pageIndex: 0,
  width: 720,
  height: 700,
  primitives: [...primitives],
  ...more,
})
const read = (...primitives: ReadonlyArray<DisplayPrimitive>) => pageText(page(primitives), measure).map(({ text, after }) => [text, after])

describe("a Word page's text", () => {
  it('joins a text box’s wrapped lines as one paragraph, and breaks after it', () => {
    // A text box's runs carry no document positions, only their logical order: each run, break and tab a million on.
    const boxed = (text: string, blockKey: string, lineIndex: number, x: number, logicalOrder: number) =>
      run(text, { blockKey, lineIndex, x, logicalOrder })
    expect(
      read(
        boxed('Lorem ', 'p1', 0, 0, 0),
        boxed('ipsum ', 'p1', 0, 48, 1),
        boxed('dolor', 'p1', 1, 0, 2),
        boxed('Next', 'p2', 0, 0, 4),
        boxed('sit ', 'p3', 0, 0, 8_000_000),
        boxed('amet', 'p3', 1, 0, 9_000_000),
        boxed('consectetur ', 'p4', 0, 0, 0),
        boxed('adipiscing', 'p4', 1, 0, 12),
        boxed('Before', 'p5', 0, 0, 0),
        boxed('after', 'p5', 1, 0, 2_000_000),
        boxed('One', 'p6', 0, 0, 0),
        boxed('Tabbed', 'p7', 0, 0, 1_000_000),
      ),
    ).toEqual([
      ['Lorem ipsum ', undefined],
      ['dolor', 'br'],
      ['Next', 'br'],
      ['sit ', undefined],
      ['amet', 'br'],
      ['consectetur ', undefined],
      ['adipiscing', 'br'],
      ['Before', 'br'],
      ['after', 'br'],
      ['One', 'br'],
      ['Tabbed', 'br'],
    ])
  })

  it('joins what is set apart only in looks, and leaves a line’s end out of a paragraph that goes on', () => {
    expect(
      read(
        placed('bold ', 0),
        placed('and not ', 5),
        placed('wrapped', 13, { lineIndex: 1, x: 0 }),
        placed('next', 30, { lineIndex: 2, x: 0 }),
      ),
    ).toEqual([
      ['bold and not ', undefined],
      ['wrapped', 'br'],
      ['next', 'br'],
    ])
  })

  it('reads in the order it is read in, not the one it is painted in', () => {
    // Right to left, the first word stands furthest right.
    const rtl = { rtl: true } as const
    expect(read(placed('עולם', 5, { ...rtl, x: 0 }), placed('שלום ', 0, { ...rtl, x: 32 }))).toEqual([['שלום עולם', 'br']])
    const boxed = (text: string, x: number, logicalOrder: number) => run(text, { bidiLevel: 1, x, logicalOrder })
    const [span] = pageText(page([boxed('ב', 0, 1), boxed('א', 8, 0)]), measure)
    expect(span).toMatchObject({ text: 'אב', dir: 'rtl', left: 0 })
    // With neither, as it is painted.
    expect(read(run('b', { x: 0 }), run('a', { x: 8 }))).toEqual([
      ['b', undefined],
      ['a', 'br'],
    ])
  })

  it('stands apart across a wide gap, with a tab in copied text where no space stands between', () => {
    expect(read(placed('Name', 0), placed('Total', 4, { x: 200 }), placed(' sum', 9, { x: 400 }))).toEqual([
      ['Name', 'tab'],
      ['Total', undefined],
      [' sum', 'br'],
    ])
  })

  it('keeps a list’s number apart from its words', () => {
    expect(read(placed('1.', 0, { listMarker: true }), placed('First', 2, { x: 16 }))).toEqual([
      ['1.', 'tab'],
      ['First', 'br'],
    ])
  })

  it('keeps links, turned words and words of another size apart', () => {
    const links = [
      placed('see ', 0),
      placed('here', 4, { href: 'https://example.com', tooltip: 'Read it' }),
      placed('#', 8, { href: '#chapter', linkTitle: 'Chapter' }),
      placed('run', 9, { href: 'javascript:alert(1)' }),
      placed('big', 12, { font: 'bold 32px Arial' }),
      placed('turned', 15, { rotationDeg: 90 }),
    ]
    const spans = pageText(page(links), measure)
    expect(spans.map(({ text, link, title }) => [text, link, title])).toEqual([
      ['see ', undefined, undefined],
      ['here', { kind: 'external', url: 'https://example.com/' }, 'Read it'],
      ['#', { kind: 'internal', bookmark: 'chapter' }, 'Chapter'],
      ['run', undefined, undefined],
      ['big', undefined, undefined],
      ['turned', undefined, undefined],
    ])
    expect(spans.at(-1)?.transform).toMatch(/^translate\(.*\) rotate\(90deg\) translate\(.*\) scaleX\(1\)$/)
    expect(spans[4]?.size).toBeCloseTo(32 / 720)
  })

  it('is cells of a table one after another, each its own', () => {
    const cell = (text: string, col: number, x: number, cellId?: string) =>
      run(text, { blockKey: 'cell', x, cell: { row: 0, col, rowSpan: 1, colSpan: 1, ...(cellId === undefined ? {} : { cellId }) } })
    expect(read(cell('A', 0, 0, 'a'), cell('B', 1, 200, 'b'), cell('C', 2, 400), cell('D', 3, 600))).toEqual([
      ['A', 'br'],
      ['B', 'br'],
      ['C', 'br'],
      ['D', 'br'],
    ])
  })

  it('reads from its top to its foot, without what only decorates it', () => {
    const glyphs: GlyphRunPrimitive = {
      kind: 'glyphRun',
      text: 'é',
      fontId: 1,
      size: 16,
      color: '#000',
      // The mark sits off the line and takes no room; the letter says where the line is.
      glyphs: [
        { id: 4, x: 2, y: 90, cluster: 0 },
        { id: 3, x: 0, y: 100, advance: 9, cluster: 0 },
      ],
      docStart: 1,
      docEnd: 2,
    } as never
    const spans = pageText(
      page([run('DRAFT'), glyphs, { ...glyphs, decorative: true }, run('rule', { decorative: true }), run('')], {
        watermarkPrimitiveCount: 1,
        header: { rId: 'h', kind: 'header', y: 0, height: 20, primitives: [run('Top')] },
        footer: { rId: 'f', kind: 'footer', y: 680, height: 20, primitives: [run('Foot')] },
        noteAreas: [{ primitives: [run('1 A note')] }, {}],
      }),
      measure,
    )
    expect(spans.map(({ text }) => text)).toEqual(['Top', 'é', '1 A note', 'Foot'])
    expect(spans[1]?.top).toBeCloseTo((100 - 16 * ((1.2 + 0.8 - 0.2) / 2)) / 700)
  })
})

describe('where a place in a Word document is', () => {
  const pages = [
    page([placed('First', 0), { kind: 'rect', x: 0, y: 0, w: 1, h: 1, fill: '#000' } as never]),
    page([], { unbuilt: true, positionSpan: [10, 19] }),
    page([], { unbuilt: true, positionSpan: [20, 40] }),
  ]
  const build = () =>
    vi.fn<(index: number) => DisplayPage | undefined>(() =>
      page([placed('later', 30, { lineIndex: 9 }), placed('Chapter', 22, { lineIndex: 4 })]),
    )

  it('is the first words at or after it', () => {
    const built = build()
    expect(positionTarget(pages, 0, built)).toEqual({ index: 0, y: 20 - 16 * 0.8 })
    expect(built).not.toHaveBeenCalled()
  })

  it('is looked for only in the pages that reach it', () => {
    const built = build()
    expect(positionTarget(pages, 21, built)).toEqual({ index: 2, y: 100 - 16 * 0.8 })
    expect(built.mock.calls).toEqual([[2]])
  })

  it('is nowhere past the last words, or where its page cannot be made', () => {
    expect(positionTarget(pages, 99, build())).toBeUndefined()
    expect(positionTarget([page([], { unbuilt: true }), ...pages.slice(1)], 21, () => undefined)).toBeUndefined()
  })
})
