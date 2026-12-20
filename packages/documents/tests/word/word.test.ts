import { waitFor } from '@althar/testing'
import { createCanvas } from '@napi-rs/canvas'
import { describe, expect, it, vi } from 'vite-plus/test'

import { openWord, search, WorkerClosedError, type Match, type Pages } from '../../src/index'
import { layerMeasure } from '../../src/pages/measure'
import { MOST_PIXELS } from '../../src/pages/pages'
import { docx, svg, zip, type Picture } from '../../src/testing/files'
import { WORD_BYTES } from '../../src/word/word'
import { failureOf } from '../../src/worker/failure'
import { app, unhurried } from '../support/app'
import { colourAt, inkIn, sizeOf } from '../support/pixels'

const opened = async (...said: Parameters<typeof docx>): Promise<Pages> => openWord(app().serve('a.docx', docx(...said)), unhurried())
const wordsOn = async (pages: Pages, index: number) => (await pages.text(index)).map(({ text }) => text)

/** A letter page's size, at 100%. */
const letter = { width: 816, height: 1056 }

/** Where a piece of text is on its page's picture. */
const areaOf = async (pages: Pages, index: number, text: string) => {
  const found = (await pages.text(index)).find((span) => span.text.includes(text))
  if (found === undefined) throw new Error(`No ${text} on page ${index}`)
  return {
    x: Math.round(found.left * letter.width),
    y: Math.round(found.top * letter.height),
    width: Math.round(found.size * letter.width * text.length * 0.5),
    height: Math.round(found.size * letter.width * 1.2),
  }
}

describe('a Word document', () => {
  it('is its pages, its words painted where they are said', async () => {
    const pages = await opened([{ text: 'Annual report', heading: true }, 'All went well.', { text: 'Second page', newPage: true }])
    expect(pages.now()).toEqual({
      sizes: [letter, letter].map((size) => ({ ...size, background: undefined })),
      versions: [0, 0],
      whole: true,
    })
    expect(await wordsOn(pages, 0)).toEqual(['Annual report', 'All went well.'])
    expect(await wordsOn(pages, 1)).toEqual(['Second page'])
    expect(await wordsOn(pages, 7)).toEqual([])
    const canvas = await pages.paint(0, 1, unhurried())
    expect(sizeOf(canvas)).toEqual(letter)
    // The page's paper is the viewer's: the picture is what stands on it.
    expect(colourAt(canvas, 5, 5)).toBe('#00000000')
    const heading = await areaOf(pages, 0, 'Annual report')
    expect(inkIn(canvas, heading)).toBeGreaterThan(200)
    expect(inkIn(canvas, { ...heading, y: 800 })).toBe(0)
    // Said once more, it is the same.
    expect(await wordsOn(pages, 0)).toEqual(['Annual report', 'All went well.'])
    expect(await pages.links(0)).toEqual([])
  })

  it('has the words of its top, foot, lists and tables, in the order they are read', async () => {
    const pages = await opened(
      [
        { text: 'First', numbered: true },
        { text: 'Second', numbered: true },
      ],
      [
        ['Name', 'Age'],
        ['Ada', '36'],
      ],
      { header: 'Company', footer: 'Confidential' },
    )
    const text = await pages.text(0)
    expect(text.map((span) => [span.text, span.after])).toEqual([
      ['Company', 'br'],
      ['1.', 'tab'],
      ['First', 'br'],
      ['2.', 'tab'],
      ['Second', 'br'],
      ['Name', 'br'],
      ['Age', 'br'],
      ['Ada', 'br'],
      ['36', 'br'],
      ['Confidential', 'br'],
    ])
    expect(text[0]?.top).toBeLessThan(0.1)
    expect(text.at(-1)?.top).toBeGreaterThan(0.9)
  })

  it('is painted as finely as asked, up to what one picture may hold', async () => {
    const pages = await opened(['Words'])
    expect(sizeOf(await pages.paint(0, 2, unhurried()))).toEqual({ width: 1632, height: 2112 })
    const most = sizeOf(await pages.paint(0, 50, unhurried()))
    expect((most?.width ?? 0) * (most?.height ?? 0)).toBeGreaterThan(MOST_PIXELS * 0.99)
    expect((most?.width ?? 0) * (most?.height ?? 0)).toBeLessThan(MOST_PIXELS * 1.01)
    expect(await pages.paint(3, 1, unhurried())).toBeNull()
  })

  it('leads out of it, and to a place in it', async () => {
    const pages = await opened([
      { text: 'Our site', link: 'https://example.com/about' },
      { text: 'To the end', link: '#end' },
      { text: 'Open this', link: 'file:///etc/passwd' },
      { text: 'The end', bookmark: 'end', newPage: true },
    ])
    const links = (await pages.text(0)).map(({ text, link }) => [text, link])
    expect(links).toEqual([
      ['Our site', { kind: 'external', url: 'https://example.com/about' }],
      ['To the end', { kind: 'internal', bookmark: 'end' }],
      ['Open this', undefined],
    ])
    const end = await pages.find('end')
    expect(end?.index).toBe(1)
    expect(end?.top).toBeCloseTo(0.09, 1)
    // Word names its start itself.
    expect(await pages.find('_top')).toEqual({ index: 0, top: 0 })
    expect(await pages.find('nowhere')).toBeNull()
  })

  it('finds what is looked for, page by page', async () => {
    const pages = await opened(['One well-known word', { text: 'A WELL-KNOWN one', newPage: true }])
    const said: Array<ReadonlyArray<Match>> = []
    await search(pages, 'well-known', 0, unhurried(), (found) => said.push(found))
    expect(said.at(-1)?.map(({ page, from }) => [page, from.offset])).toEqual([
      [0, 4],
      [1, 2],
    ])
  })

  it('lays out what none of the app’s faces has, and paints it with the system’s', async () => {
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const said = ['漢字かな', '한국', 'สวัสดี', '🏃🏽‍♀️ ran', 'שלום', { text: '明朝', font: 'MS Mincho' }]
    const pages = await opened(said)
    const spans = await pages.text(0)
    expect(spans.map(({ text }) => text)).toEqual(said.map((one) => (typeof one === 'string' ? one : one.text)))
    expect(spans.map(({ dir }) => dir)).toEqual(['ltr', 'ltr', 'ltr', 'ltr', 'rtl', 'ltr'])
    // These are as wide as a letter is high, whichever font the system has for them.
    const measure = layerMeasure()!
    const wide = (index: number) =>
      Number(/scaleX\((.+)\)/.exec(spans[index]?.transform ?? '')?.[1]) * measure.width(spans[index]?.text ?? '')
    expect(wide(0)).toBeCloseTo(4)
    expect(wide(1)).toBeCloseTo(2)
    expect(wide(5)).toBeCloseTo(2)
    expect(sizeOf(await pages.paint(0, 1, unhurried()))).toEqual(letter)
    warned.mockRestore()
  })
})

describe("a Word document's pictures", () => {
  const photo = async (): Promise<Picture> => {
    const canvas = createCanvas(40, 20)
    canvas.getContext('2d').fillStyle = '#cc0000'
    canvas.getContext('2d').fillRect(0, 0, 40, 20)
    return { kind: 'png', bytes: new Uint8Array(await canvas.encode('png')), width: 200, height: 100 }
  }

  it('are painted in their place', async () => {
    const pages = await opened([{ text: '', picture: await photo() }])
    expect(colourAt(await pages.paint(0, 1, unhurried()), 96 + 100, 96 + 50)).toBe('#cc0000')
  })

  it('are painted at once where the window draws them, and again finer as the page is seen larger', async () => {
    const pages = await opened([{ text: '', picture: { kind: 'svg', bytes: svg('#7a3ff0', 200, 100), width: 200, height: 100 } }])
    for (const density of [1, 2])
      expect(colourAt(await pages.paint(0, density, unhurried()), (96 + 100) * density, (96 + 50) * density)).toBe('#7a3ff0')
  })

  it('are a grey box where they don’t read', async () => {
    const pages = await opened([{ text: '', picture: { kind: 'png', bytes: 'not a picture', width: 200, height: 100 } }])
    expect(colourAt(await pages.paint(0, 1, unhurried()), 96 + 100, 96 + 50)).toBe('#e6e6e6')
  })
})

describe('a long Word document', () => {
  /** Enough for some forty pages. */
  const long = docx([
    ...Array.from({ length: 1200 }, (_, at) =>
      at % 100 === 0 ? { text: `Chapter ${at / 100}`, heading: true as const, bookmark: `c${at / 100}` } : `Line ${at}`,
    ),
    { text: 'The very end', bookmark: 'end' },
  ])

  it('shows its first pages at once, and the rest as they are laid out', async () => {
    const pages = await openWord(app().serve('a.docx', long), unhurried())
    const first = pages.now()
    expect(first.whole).toBe(false)
    expect(first.sizes.length).toBeLessThan(10)
    const changed = vi.fn<() => void>()
    const off = pages.onChange(changed)
    const before = await pages.paint(0, 1, unhurried())
    expect(before).not.toBeNull()
    const whole = await waitFor(
      () => pages.now(),
      (now) => now.whole,
    )
    expect(changed).toHaveBeenCalledTimes(1)
    expect(whole.sizes.length).toBeGreaterThan(20)
    // What was shown is as it was, so its picture can stay.
    expect(whole.versions[0]).toBe(0)
    off()
    const last = whole.sizes.length - 1
    expect(await pages.find('end')).toMatchObject({ index: last })
    expect(await wordsOn(pages, last)).toContain('The very end')
  })

  it('reads the same however far back the person goes', async () => {
    const pages = await openWord(app().serve('a.docx', long), unhurried())
    await waitFor(() => pages.now().whole)
    const { sizes } = pages.now()
    const start = await wordsOn(pages, 0)
    const inked = async (index: number) => inkIn(await pages.paint(index, 1, unhurried()), { x: 0, y: 0, ...letter })
    const ink = await inked(0)
    for (let index = 4; index < sizes.length; index += 4) expect(await inked(index), `page ${index}`).toBeGreaterThan(500)
    expect(await inked(0)).toBe(ink)
    expect(await wordsOn(pages, 0)).toEqual(start)
  })
})

describe('a Word document that does not open', () => {
  it.each([
    ['damaged', 'is no zip', new TextEncoder().encode('Only words.'.repeat(10)), 0],
    ['password', 'is locked', new Uint8Array([0xd0, 0xcf, 0x11, 0xe0, ...Array<number>(600).fill(0)]), 0],
    ['damaged', 'holds no document', zip({ 'readme.txt': 'Nothing here' }), 1],
    ['damaged', 'holds one that breaks off', zip({ '[Content_Types].xml': '<Types/>', 'word/document.xml': '<w:document><w:bo' }), 1],
  ])('is %s where it %s', async (failure, _, file, started) => {
    const { serve, workers, running } = app()
    expect(await openWord(serve('a.docx', file), unhurried()).catch(failureOf)).toBe(failure)
    expect([workers.length, running()]).toEqual([started, 0])
  })

  it('is too large where it is more than its engine holds, and never asked for', async () => {
    const { serve, asked } = app()
    const file = { ...serve('a.docx', docx(['One'])), bytes: WORD_BYTES + 1 }
    expect(await openWord(file, unhurried()).catch(failureOf)).toBe('too-large')
    expect(asked).toEqual([])
  })
})

describe('a Word document closed', () => {
  it('stops its worker, and what is asked of it then says so', async () => {
    const { serve, running } = app()
    const pages = await openWord(serve('a.docx', docx(['One'])), unhurried())
    expect(running()).toBe(1)
    pages.close()
    expect(running()).toBe(0)
    await expect(pages.text(0)).rejects.toBeInstanceOf(WorkerClosedError)
    await expect(pages.paint(0, 1, unhurried())).rejects.toBeInstanceOf(WorkerClosedError)
  })

  it('as it opens stops its worker too', async () => {
    const closed = new AbortController()
    const { serve, running, workers } = app(() => queueMicrotask(() => closed.abort()))
    await expect(openWord(serve('a.docx', docx(['One'])), closed.signal)).rejects.toBeInstanceOf(WorkerClosedError)
    expect([workers.length, running()]).toEqual([1, 0])
  })

  it('drops a page that scrolled away before it was painted', async () => {
    const pages = await opened(['One'])
    const gone = new AbortController()
    const painting = pages.paint(0, 1, gone.signal)
    gone.abort()
    await expect(painting).rejects.toBeInstanceOf(WorkerClosedError)
    expect(await pages.paint(0, 1, unhurried())).not.toBeNull()
  })
})
