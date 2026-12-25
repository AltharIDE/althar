import { waitFor } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vite-plus/test'

import { openPdf, type Pages } from '../../src/index'
import { PDF_BYTES, PDF_PAGES } from '../../src/pdf/pdf'
import { MOST_PIXELS } from '../../src/pages/pages'
import { pdf } from '../../src/testing/files'
import { failureOf } from '../../src/worker/failure'
import { app, partOf, unhurried } from '../support/app'
import { colourAt, inkIn, sizeOf } from '../support/pixels'

const wordsOn = async (pages: Pages, index: number) => (await pages.text(index)).map(({ text }) => text)

/** Opens a PDF of this, in an app of its own. */
const opened = async (file: Uint8Array, password?: string) => {
  const { serve } = app()
  return openPdf(serve('a.pdf', file), unhurried(), password === undefined ? {} : { password })
}

afterEach(() => {
  vi.restoreAllMocks()
})

describe('a PDF', () => {
  it('is its pages, at their own sizes, turned as they are shown', async () => {
    const pages = await opened(
      pdf([{ lines: ['Letter'] }, { lines: ['Small'], size: [300, 150] }, { lines: ['Turned'], size: [300, 150], turned: 90 }]),
    )
    expect(pages.now()).toEqual({
      // A point is 4/3 of a CSS pixel.
      sizes: [
        { width: 816, height: 1056 },
        { width: 400, height: 200 },
        { width: 200, height: 400 },
      ],
      versions: [0, 0, 0],
      whole: true,
    })
  })

  it('gives the sizes of its later pages as they are read, the first one’s until then', async () => {
    const pages = await opened(pdf([...Array.from({ length: 5 }, () => ({ lines: ['Letter'] })), { lines: ['Small'], size: [300, 150] }]))
    const letter = { width: 816, height: 1056 }
    expect(pages.now().sizes[5]).toEqual(letter)
    const changed = vi.fn<() => void>()
    const off = pages.onChange(changed)
    expect(await wordsOn(pages, 5)).toEqual(['Small'])
    expect(pages.now().sizes).toEqual([letter, letter, letter, letter, letter, { width: 400, height: 200 }])
    expect(changed).toHaveBeenCalledTimes(1)
    await pages.text(4)
    expect(changed).toHaveBeenCalledTimes(1)
    off()
  })

  it('says its words where they are painted, line after line', async () => {
    const pages = await opened(pdf([{ lines: ['Annual report', 'Second line'] }]))
    const [first, second] = await pages.text(0)
    expect([first, second]).toMatchObject([
      { text: 'Annual report', after: 'br' },
      { text: 'Second line', dir: 'ltr' },
    ])
    expect(first?.left).toBeCloseTo(72 / 612)
    expect(first?.size).toBeCloseTo(18 / 612)
    // The lines are 24 points apart.
    expect((second?.top ?? 0) - (first?.top ?? 0)).toBeCloseTo(24 / 792)
    const canvas = await pages.paint(0, 1, unhurried())
    const line = { x: Math.round((first?.left ?? 0) * 816), y: Math.round((first?.top ?? 0) * 1056), width: 150, height: 29 }
    expect(inkIn(canvas, line)).toBeGreaterThan(200)
    expect(inkIn(canvas, { ...line, y: 500 })).toBe(0)
    expect(colourAt(canvas, 5, 5)).toBe('#ffffff')
  })

  it('is painted as finely as asked, up to what one picture may hold', async () => {
    const pages = await opened(pdf([{ lines: ['One'] }, { lines: ['Huge'], size: [3000, 3000] }]))
    expect(sizeOf(await pages.paint(0, 2, unhurried()))).toEqual({ width: 1632, height: 2112 })
    const huge = sizeOf(await pages.paint(1, 2, unhurried()))
    expect(huge?.width).toBe(huge?.height)
    expect((huge?.width ?? 0) * (huge?.height ?? 0)).toBeLessThanOrEqual(MOST_PIXELS)
    expect(huge?.width).toBeGreaterThan(3900)
  })

  it('isn’t painted once its page has scrolled away, before or as it is drawn', async () => {
    const pages = await opened(pdf([{ lines: ['One'] }]))
    expect(await pages.paint(0, 1, AbortSignal.abort())).toBeNull()
    const gone = new AbortController()
    const { createElement } = document
    vi.spyOn(document, 'createElement').mockImplementationOnce((name: string) => {
      queueMicrotask(() => gone.abort())
      return createElement(name)
    })
    expect(await pages.paint(0, 1, gone.signal)).toBeNull()
    // The next one is, all the same.
    expect(await pages.paint(0, 1, unhurried())).not.toBeNull()
  })

  it('draws a font every reader has from the app’s own files', async () => {
    const { serve, asked } = app()
    const pages = await openPdf(serve('a.pdf', pdf([{ lines: ['abc'], font: 'Symbol' }])), unhurried())
    const canvas = await pages.paint(0, 1, unhurried())
    expect(inkIn(canvas, { x: 90, y: 90, width: 100, height: 40 })).toBeGreaterThan(20)
    expect(asked.some(({ path }) => path.endsWith('standard_fonts/FoxitSymbol.pfb'))).toBe(true)
  })
})

describe('a PDF past what a window can show', () => {
  it('is refused by its size alone, before anything of it is read or made', async () => {
    const asked = vi
      .spyOn(globalThis, 'fetch')
      .mockImplementation(
        async () => new Response(new Uint8Array([37]), { status: 206, headers: { 'content-range': `bytes 0-0/${PDF_BYTES + 1}` } }),
      )
    expect(failureOf(await openPdf({ url: 'https://app.test/a.pdf' }, unhurried()).catch((error: unknown) => error))).toBe('too-large')
    expect(asked).toHaveBeenCalledTimes(1)
  })

  it('is refused by the pages it says it has, before room is made for each', async () => {
    const many = pdf(Array.from({ length: PDF_PAGES + 1 }, () => ({ lines: [] })))
    expect(failureOf(await opened(many).catch((error: unknown) => error))).toBe('too-large')
  })
})

describe("a PDF's links", () => {
  it('lead out of it, or to another place in it', async () => {
    const pages = await opened(
      pdf([
        { lines: ['Out'], link: 'https://example.com/report' },
        { lines: ['In'], link: 3 },
        { lines: ['Named'], link: '#middle' },
        { lines: ['There'], name: 'middle' },
      ]),
    )
    const [out] = await pages.links(0)
    expect(out?.link).toEqual({ kind: 'external', url: 'https://example.com/report' })
    expect(out?.left).toBeCloseTo(72 / 612)
    expect(out?.width).toBeCloseTo(228 / 612)
    expect(out?.top).toBeCloseTo((792 - 718) / 792)
    expect(out?.height).toBeCloseTo(24 / 792)

    const bookmarkOf = async (index: number) => {
      const [area] = await pages.links(index)
      return area?.link.kind === 'internal' ? area.link.bookmark : ''
    }
    const third = await pages.find(await bookmarkOf(1))
    expect(third?.index).toBe(2)
    expect(third?.top).toBeCloseTo((792 - 720) / 792)
    expect(await pages.find(await bookmarkOf(2))).toEqual({ index: 3, top: 0.5 })
    expect(await pages.links(3)).toEqual([])
  })

  it('never run a script, nor open what Althar wouldn’t', async () => {
    const pages = await opened(
      pdf([
        { lines: ['Run me'], script: 'app.alert(1); this.submitForm("https://example.com")' },
        { lines: ['File'], link: 'file:///etc/passwd' },
        { lines: ['Code'], link: 'javascript:alert(1)' },
      ]),
    )
    expect(await Promise.all([0, 1, 2].map((index) => pages.links(index)))).toEqual([[], [], []])
  })

  it('lead nowhere where the place isn’t in it', async () => {
    const pages = await opened(pdf([{ lines: ['One'] }, { lines: ['Two'] }]))
    expect(await pages.find('"nowhere"')).toBeNull()
    expect(await pages.find('[null]')).toBeNull()
    expect(await pages.find('[7, {"name":"Fit"}]')).toBeNull()
    expect(await pages.find('[-1, {"name":"Fit"}]')).toBeNull()
    // A page by its number, with no place on it, is its top; one past its end, its end.
    expect(await pages.find('[1, {"name":"Fit"}]')).toEqual({ index: 1, top: 0 })
    expect(await pages.find('[1, {"name":"XYZ"}, 0, -50, null]')).toEqual({ index: 1, top: 1 })
    expect(await pages.find('[1, {"name":"XYZ"}, 0, 9000, null]')).toEqual({ index: 1, top: 0 })
  })
})

describe('a locked PDF', () => {
  const locked = pdf([{ lines: ['For her eyes'], link: 'https://example.com/secret' }], { locked: true })

  it('asks for its password, and says where the one given is wrong', async () => {
    const { serve, running } = app()
    const file = serve('a.pdf', locked)
    expect(await openPdf(file, unhurried()).catch(failureOf)).toBe('password')
    expect(await openPdf(file, unhurried(), { password: 'open' }).catch(failureOf)).toBe('wrong-password')
    await waitFor(() => running() === 0)
  })

  it('opens by its password', async () => {
    const pages = await opened(locked, 'sesame')
    expect(await wordsOn(pages, 0)).toEqual(['For her eyes'])
    expect((await pages.links(0))[0]?.link).toEqual({ kind: 'external', url: 'https://example.com/secret' })
  })
})

describe('a PDF that does not open', () => {
  it.each([
    ['nothing', new Uint8Array()],
    ['no PDF', new TextEncoder().encode('Only words, whatever its name says.')],
    ['one without its pages', pdf([{ lines: ['One'] }]).slice(0, 60)],
  ])('is damaged where it is %s', async (_, file) => {
    const { serve, running } = app()
    expect(await openPdf(serve('a.pdf', file), unhurried()).catch(failureOf)).toBe('damaged')
    await waitFor(() => running() === 0)
  })

  it('is gone where nobody has it, and starts no worker', async () => {
    const { workers } = app()
    expect(await openPdf({ url: 'https://althar.test/none.pdf' }, unhurried()).catch(failureOf)).toBe('gone')
    expect(workers).toEqual([])
  })
})

describe('a large PDF', () => {
  /** Its second page alone is three pieces long. */
  const large = pdf([
    { lines: ['First'] },
    { lines: ['Second', ...Array.from({ length: 16_000 }, (_, index) => `Line ${index} `.padEnd(90, '.'))] },
    { lines: ['Third'] },
  ])

  it('is read a piece at a time, as its pages are', async () => {
    const { serve, asked } = app()
    const pages = await openPdf(serve('a.pdf', large), unhurried())
    expect(pages.now().sizes).toHaveLength(3)
    expect(await wordsOn(pages, 2)).toEqual(['Third'])
    const middle = `bytes=${512 * 1024}-`
    expect(asked.every(({ range }) => range?.startsWith(middle) === false)).toBe(true)
    expect((await wordsOn(pages, 1))[0]).toBe('Second')
    expect(asked.some(({ range }) => range?.startsWith(middle) === true)).toBe(true)
  })

  it('says that it changed where what comes next is of another', async () => {
    const { answer } = app()
    let read = 0
    const file = answer('a.pdf', (request) => {
      read += 1
      return partOf(read === 1 ? large : large.slice(0, -100), request)
    })
    expect(await openPdf(file, unhurried()).catch(failureOf)).toBe('changed')
  })

  it('is away where the workspace goes away as its pages are read', async () => {
    const { answer } = app()
    let here = true
    const file = answer('a.pdf', (request) => (here ? partOf(large, request) : new Response(null, { status: 502 })))
    const pages = await openPdf(file, unhurried())
    here = false
    expect(await pages.text(1).catch(failureOf)).toBe('away')
    expect(await pages.paint(1, 1, unhurried()).catch(failureOf)).toBe('away')
  })
})

describe('a PDF closed', () => {
  it('stops both its workers', async () => {
    const { serve, running, workers } = app()
    const pages = await openPdf(serve('a.pdf', pdf([{ lines: ['One'] }])), unhurried())
    expect([workers.length, running()]).toEqual([2, 2])
    pages.close()
    await waitFor(() => running() === 0)
  })

  it('as it opens stops them too, and says it was given up', async () => {
    const closed = new AbortController()
    const { serve, running, workers } = app(() => queueMicrotask(() => closed.abort()))
    const opening = openPdf(serve('a.pdf', pdf([{ lines: ['One'] }])), closed.signal).catch((error: unknown) => error)
    expect(await opening).toBeInstanceOf(Error)
    expect(workers).toHaveLength(2)
    await waitFor(() => running() === 0)
  })
})
