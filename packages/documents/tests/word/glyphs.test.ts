import type { DisplayPage, GlyphRunPrimitive } from '@betteroffice/docx/layout/render'
import { describe, expect, it } from 'vite-plus/test'

import { withWholeMissingGlyphs } from '../../src/word/glyphs'

/** Where every letter is `letter` pixels wide. */
const measuring = (letter: number) =>
  ({ font: '', measureText: (text: string) => ({ width: [...text].length * letter }) }) as unknown as OffscreenCanvasRenderingContext2D

/** Words the engine set: with the letters of a face, or, where no face has them, as missing ones, ten pixels each. */
const run = (text: string, start: number, more: Partial<GlyphRunPrimitive> = {}): GlyphRunPrimitive =>
  ({
    kind: 'glyphRun',
    text,
    fontId: 1,
    size: 20,
    color: '#000',
    fallbackFont: '20px Noto',
    docStart: start,
    docEnd: start + text.length,
    glyphs: [...text].map((_, at) => ({ id: 0, x: (start + at) * 10, y: 50, advance: 10, cluster: at })),
    ...more,
  }) as GlyphRunPrimitive
const known = (text: string, start: number) => {
  const one = run(text, start)
  return { ...one, glyphs: one.glyphs.map((glyph) => ({ ...glyph, id: 7 })) }
}

const page = (primitives: ReadonlyArray<GlyphRunPrimitive>, more: Partial<DisplayPage> = {}): DisplayPage => ({
  pageIndex: 0,
  width: 720,
  height: 700,
  primitives: [...primitives],
  ...more,
})
const texts = (painted: { readonly primitives?: DisplayPage['primitives'] } | undefined) =>
  painted?.primitives?.map((one) => (one.kind === 'glyphRun' ? one.text : one.kind))
const joined = (...runs: ReadonlyArray<GlyphRunPrimitive>) => texts(withWholeMissingGlyphs(page(runs), measuring(10)))

describe('words no bundled face has', () => {
  it('are painted whole, so their marks join their letters', () => {
    expect(joined(run('ส', 0), run('ว', 1), run('ั', 2), known(' and', 3))).toEqual(['สวั', ' and'])
    const [word] = withWholeMissingGlyphs(page([run('ส', 0), run('ว', 1)]), measuring(10)).primitives as ReadonlyArray<GlyphRunPrimitive>
    // Each glyph says which bytes of the text are its own.
    expect(word?.glyphs.map(({ cluster }) => cluster)).toEqual([0, 3])
    expect([word?.docStart, word?.docEnd]).toEqual([0, 2])
  })

  it('join only what follows them on their line, in the same look', () => {
    expect(joined(run('ส', 0), run('ว', 5))).toEqual(['ส', 'ว'])
    expect(joined(run('ส', 0), run('ว', 1, { color: '#f00' }))).toEqual(['ส', 'ว'])
    expect(joined(run('ส', 0), { ...run('ว', 1), glyphs: [{ id: 0, x: 0, y: 90, cluster: 0 }] as never })).toEqual(['ส', 'ว'])
    const apart = { ...run('ส', 0) }
    delete apart.docEnd
    expect(joined(apart, run('ว', 1))).toEqual(['ส', 'ว'])
  })

  it('keep an emoji’s parts together, whichever face has them', () => {
    expect(joined(run('🏃', 0), known('‍', 2), known('♀', 3), known('️', 4), known('a', 5))).toEqual(['🏃‍♀️', 'a'])
    // Not a word that only follows one, nor what runs the other way.
    expect(joined(run('🏃', 0), known('a', 2))).toEqual(['🏃', 'a'])
    expect(joined(run('🏃', 0), { ...known('️', 2), rtl: true })).toEqual(['🏃', '️'])
  })

  it('shrink into the room they were given, rather than over the words after them', () => {
    const [wide] = withWholeMissingGlyphs(page([run('สวัส', 0)]), measuring(20)).primitives as ReadonlyArray<GlyphRunPrimitive>
    expect(wide?.fallbackFont).toBe('10px Noto')
    const bare = run('สวัส', 0)
    delete bare.fallbackFont
    const [plain] = withWholeMissingGlyphs(page([bare]), measuring(40)).primitives as ReadonlyArray<GlyphRunPrimitive>
    expect(plain?.fallbackFont).toBe('5px sans-serif')
    // With no room said, they are left as they are.
    const [none] = withWholeMissingGlyphs(page([run('ส', 0, { glyphs: [{ id: 0, x: 0, y: 0, cluster: 0 }] as never })]), measuring(20))
      .primitives as ReadonlyArray<GlyphRunPrimitive>
    expect(none?.fallbackFont).toBe('20px Noto')
  })
})

it('looks at a page’s top, foot, notes and watermark too, each apart', () => {
  const two = (start: number) => [run('ส', start), run('ว', start + 1)]
  const painted = withWholeMissingGlyphs(
    page([...two(0), ...two(2)], {
      watermarkPrimitiveCount: 2,
      header: { rId: 'h', kind: 'header', y: 0, height: 20, primitives: two(0) },
      footer: { rId: 'f', kind: 'footer', y: 680, height: 20, primitives: two(0) },
      noteAreas: [{ primitives: two(0) }, {}],
    }),
    measuring(10),
  )
  expect(painted.watermarkPrimitiveCount).toBe(1)
  expect(texts(painted)).toEqual(['สว', 'สว'])
  expect([texts(painted.header), texts(painted.footer), ...(painted.noteAreas ?? []).map(texts)]).toEqual([
    ['สว'],
    ['สว'],
    ['สว'],
    undefined,
  ])
})

it('leaves a page as it is where its faces have every letter', () => {
  const plain = page([known('abc', 0)])
  expect(withWholeMissingGlyphs(plain, measuring(10))).toBe(plain)
})
