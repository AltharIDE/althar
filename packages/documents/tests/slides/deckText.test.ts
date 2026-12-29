import { initWasm, openPresentation } from '@betteroffice/pptx'
import { beforeAll, describe, expect, it } from 'vite-plus/test'

import { deckText } from '../../src/slides/deckText'
import { pptx, svg, type DeckLook, type Slide } from '../../src/testing/files'

/* Which fonts and scripts a deck is drawn with, read before any of it is laid out. */

beforeAll(() => initWasm())

const read = (
  slides: ReadonlyArray<Slide>,
  look: DeckLook = {},
  change: (bytes: Uint8Array<ArrayBuffer>) => Uint8Array = (bytes) => bytes,
) => {
  const bytes = pptx(slides, look)
  const snapshot = openPresentation(bytes).snapshot()
  return deckText(change(bytes), snapshot)
}

const regular = { bold: false, italic: false }
const bold = { bold: true, italic: false }
const names = ({ families }: ReturnType<typeof deckText>) => families.map(({ name }) => name)

describe("a deck's fonts", () => {
  it("are its theme's for the text that names none, then those it writes most in", () => {
    const text = read(
      [
        { title: 'Short', font: 'Georgia' },
        { title: 'A much longer title', font: 'Cambria' },
        { title: 'Longer', font: 'georgia ', bold: true },
        { title: 'The heading’s', font: '+mj-lt' },
        { title: 'The body’s' },
      ],
      { heading: 'Verdana', body: 'Calibri' },
    )
    expect(names(text)).toEqual(['Calibri', 'Cambria', 'Verdana', 'Georgia'])
    // Its first face is the one its plain text is drawn with.
    expect(text.families[3]?.styles).toEqual([regular, bold])
  })

  it("have the ones its master gives to titles, though no slide's text says so", () => {
    const { families } = read([{ title: 'Plain' }], { body: 'Calibri', titles: { font: 'Georgia', bold: true } })
    expect(families).toEqual([
      { name: 'Calibri', styles: [regular] },
      { name: 'Georgia', styles: [bold] },
    ])
    expect(names(read([{ title: 'Plain' }], { heading: 'Verdana', titles: { font: '+mj-lt' } }))).toEqual(['Arial', 'Verdana'])
  })

  it('are read from tables too', () => {
    const { scripts } = read([{ title: 'Table', table: [['שלום']] }])
    expect(scripts).toEqual(['hebrew'])
  })
})

describe("a deck's scripts", () => {
  it.each([
    ['none past Latin', 'Café', []],
    ['Hebrew and Arabic', 'שלום سلام', ['hebrew', 'arabic']],
    ['Chinese', '漢字', ['cjk-sc']],
    // Their faces draw the Chinese characters mixed in.
    ['Japanese', '漢字かな', ['cjk-jp']],
    ['Korean', '漢字 한국', ['cjk-kr']],
  ])('are %s', (_, title, scripts) => {
    expect(read([{ title }]).scripts).toEqual(scripts)
  })

  it('are those its charts are labelled in', () => {
    expect(read([{ title: 'Growth', bars: { 春: 2 } }]).scripts).toEqual(['cjk-sc'])
  })
})

/** Changes a package from its end record, 22 bytes from its end, on. */
const at = (bytes: Uint8Array<ArrayBuffer>, change: (view: DataView, end: number) => void) => {
  change(new DataView(bytes.buffer), bytes.length - 22)
  return bytes
}

describe('a deck with pictures', () => {
  const picture = { kind: 'svg', bytes: svg('#7a3ff0'), width: 40, height: 20 } as const
  const slides: ReadonlyArray<Slide> = [
    { title: 'One', font: 'Georgia', picture },
    { title: 'Two', hidden: true, picture },
  ]
  const whole = {
    families: [
      { name: 'Calibri', styles: [regular] },
      { name: 'Georgia', styles: [regular] },
    ],
    scripts: [],
    hidden: [false, true],
  }

  it('is read without them', () => {
    expect(read(slides, { body: 'Calibri' })).toEqual(whole)
  })

  it('is read where something is said after its end', () => {
    const noted = (bytes: Uint8Array<ArrayBuffer>) => {
      const more = new Uint8Array(bytes.length + 5)
      more.set(bytes)
      more.set(new TextEncoder().encode('Noted'), bytes.length)
      return at(more, (view, end) => view.setUint16(end - 5 + 20, 5, true))
    }
    expect(read(slides, { body: 'Calibri' }, noted)).toEqual(whole)
  })

  // The slides as they were opened say less: not which are hidden, nor the theme's fonts.
  const said = { families: [{ name: 'Georgia', styles: [regular] }], scripts: [], hidden: [false, false] }
  it.each<readonly [string, (bytes: Uint8Array<ArrayBuffer>) => Uint8Array]>([
    ['is no package', () => new TextEncoder().encode('Only words')],
    ['ends before its end', (bytes) => bytes.slice(0, -22)],
    ['lists too many files for a plain one', (bytes) => at(bytes, (view, end) => view.setUint16(end + 10, 0xffff, true))],
    ['lists files it has not', (bytes) => at(bytes, (view, end) => view.setUint16(end + 10, 900, true))],
    [
      'has a file past its list',
      (bytes) => at(bytes, (view, end) => view.setUint32(view.getUint32(end + 16, true) + 42, 0x7fffffff, true)),
    ],
  ])('is read from its slides where its package %s', (_, change) => {
    expect(read(slides, { body: 'Calibri' }, change)).toEqual(said)
  })
})
