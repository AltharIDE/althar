import { describe, expect, it } from 'vite-plus/test'

import { cjkMetrics, isCjkMetrics, SYSTEM_CJK } from '../../src/office/cjkMetrics'
import { isCjk, loadFace, presentationFace, sheetFace, wordFonts } from '../../src/office/fonts'
import { externalUrl, wordLink } from '../../src/office/links'
import { app } from '../support/app'

describe('a link out of a document', () => {
  it('is one the host opens outside the app', () => {
    expect(externalUrl('HTTPS://Example.com/a b')).toBe('https://example.com/a%20b')
    expect(externalUrl('mailto:ada@example.com')).toBe('mailto:ada@example.com')
    for (const refused of ['javascript:alert(1)', 'file:///etc/passwd', 'tel:+361', 'ms-word:ofe|u|https://example.com', 'report.docx', ''])
      expect(externalUrl(refused), refused).toBeUndefined()
  })

  it('is a place in it where it starts with a #', () => {
    expect(wordLink('#chapter')).toEqual({ kind: 'internal', bookmark: 'chapter' })
    expect(wordLink('https://example.com/')).toEqual({ kind: 'external', url: 'https://example.com/' })
    for (const none of ['#', '', undefined, 'javascript:alert(1)']) expect(wordLink(none)).toBeUndefined()
  })
})

describe('the face for a family the app has none of its own of', () => {
  it('is the one of the same widths, and of the same look', () => {
    expect(presentationFace('Calibri', true, false)).toMatchObject({ family: 'Carlito', weight: 700, style: 'normal' })
    expect(sheetFace('Cambria', false, true)).toMatchObject({ family: 'Caladea', style: 'italic' })
  })

  it('is PowerPoint’s own stand-in on a slide, and none in a sheet, whose browser has one', () => {
    expect(presentationFace('No Such Family', false, false)).toMatchObject({ weight: 400, style: 'normal' })
    expect(sheetFace('No Such Family', false, false)).toBeUndefined()
  })

  it('is never tens of megabytes of Chinese, Japanese or Korean', async () => {
    for (const family of ['MS Mincho', 'SimSun', 'Malgun Gothic']) {
      expect(isCjk(presentationFace(family, false, false)), family).toBe(false)
      expect(sheetFace(family, false, false), family).toBeUndefined()
    }
  })

  it('loads from the app’s own files', async () => {
    const { asked } = app()
    const fonts = wordFonts()
    const faces = [
      fonts.resolve('Calibri', false, false),
      fonts.resolveFamily?.('Inter', false, false),
      fonts.resolveScriptFallback?.('hebrew', false, false),
      fonts.resolveLastResort?.('No Such Family', false, false),
    ]
    for (const load of faces) expect((await load?.())?.byteLength ?? 0).toBeGreaterThan(10_000)
    expect(fonts.resolve('No Such Family', false, false)).toBeUndefined()
    // Each from beside the engine's code, so nothing at all is asked of a server.
    expect(asked).toEqual([])
  })
})

describe('Chinese, Japanese and Korean text', () => {
  it('is laid out by a face that says only how wide it is', async () => {
    const face = wordFonts().resolveScriptFallback?.('cjk-jp', false, false)
    const bytes = (await face?.()) ?? new ArrayBuffer(0)
    expect(bytes.byteLength).toBeLessThan(1024)
    expect(isCjkMetrics(bytes)).toBe(true)
    expect(isCjkMetrics(await loadFace(presentationFace('Calibri', false, false)))).toBe(false)
    // A copy each time, as an engine keeps what it is given.
    expect(cjkMetrics()).not.toBe(cjkMetrics())
    expect(new Uint8Array(cjkMetrics())).toEqual(new Uint8Array(bytes))
  })

  it('is a font a font reader takes: full characters one em wide, half ones half', () => {
    const font = new DataView(cjkMetrics())
    const tables = new Map<string, number>()
    for (let at = 0; at < font.getUint16(4); at += 1) {
      const record = 12 + at * 16
      const name = [0, 1, 2, 3].map((letter) => String.fromCharCode(font.getUint8(record + letter))).join('')
      tables.set(name, font.getUint32(record + 8))
      // Each table's sum is what its directory says.
      let sum = 0
      for (let byte = 0; byte < font.getUint32(record + 12); byte += 4) sum = (sum + wordAt(font, font.getUint32(record + 8) + byte)) >>> 0
      expect(sum, name).toBe(font.getUint32(record + 4))
    }
    expect([...tables.keys()]).toEqual([...tables.keys()].toSorted())
    const em = font.getUint16(tables.get('head')! + 18)
    const groups = tables.get('cmap')! + 12
    const widthOf = (character: string) => {
      for (let at = groups + 16; ; at += 12)
        if (font.getUint32(at) <= character.codePointAt(0)! && character.codePointAt(0)! <= font.getUint32(at + 4))
          return font.getUint16(tables.get('hmtx')! + font.getUint32(at + 8) * 4) / em
    }
    expect(['中', 'あ', '한', '。', '𠮷'].map(widthOf)).toEqual([1, 1, 1, 1, 1])
    expect(['ｱ', 'ﾡ'].map(widthOf)).toEqual([0.5, 0.5])
  })

  it('is painted with the face each system has', () => {
    for (const name of ['PingFangSC-Regular', 'Microsoft YaHei', 'Noto Sans CJK SC']) expect(SYSTEM_CJK).toContain(`local("${name}")`)
  })
})

const wordAt = (view: DataView, at: number) =>
  ((at < view.byteLength ? view.getUint8(at) : 0) * 2 ** 24 +
    (at + 1 < view.byteLength ? view.getUint8(at + 1) : 0) * 2 ** 16 +
    (at + 2 < view.byteLength ? view.getUint8(at + 2) : 0) * 2 ** 8 +
    (at + 3 < view.byteLength ? view.getUint8(at + 3) : 0)) >>>
  0
