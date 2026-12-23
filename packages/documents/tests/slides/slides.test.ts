import { createCanvas } from '@napi-rs/canvas'
import { describe, expect, it, vi } from 'vite-plus/test'

import { openSlides, WorkerClosedError, type Pages } from '../../src/index'
import { SLIDES_BYTES } from '../../src/slides/slides'
import { pptx, svg, zip, type Slide } from '../../src/testing/files'
import { failureOf } from '../../src/worker/failure'
import { app, unhurried } from '../support/app'
import { colourAt, inkIn, sizeOf } from '../support/pixels'

const opened = async (...slides: ReadonlyArray<Slide>): Promise<Pages> => openSlides(app().serve('a.pptx', pptx(slides)), unhurried())
const wordsOn = async (pages: Pages, index: number) => (await pages.text(index)).map(({ text }) => text)

/** A picture stands at the left of a slide, under its title. */
const at = { x: 64, y: Math.round(1900000 / 9525) }

const photo = async (width: number, height: number, colour: string) => {
  const canvas = createCanvas(width, height)
  canvas.getContext('2d').fillStyle = colour
  canvas.getContext('2d').fillRect(0, 0, width, height)
  return { kind: 'png' as const, bytes: new Uint8Array(await canvas.encode('png')) }
}

describe('a deck', () => {
  it('is its slides as pages, with what is said under each, and those left out marked', async () => {
    const pages = await opened(
      { title: 'Results', lines: ['Up by half', 'Costs down'], notes: 'Thank the team.' },
      { title: 'Backup', hidden: true },
    )
    const size = { width: 1280, height: 720 }
    expect(pages.now()).toEqual({
      sizes: [
        { ...size, hidden: false, notes: 'Thank the team.' },
        { ...size, hidden: true, notes: undefined },
      ],
      versions: [0, 0],
      whole: true,
    })
    const text = await pages.text(0)
    expect(text.map((span) => [span.text, span.after])).toEqual([
      ['Results', 'br'],
      ['Up by half', 'br'],
      ['Costs down', 'br'],
    ])
    // 44 points, at the title's place.
    expect(text[0]?.size).toBeCloseTo((44 * 96) / 72 / 1280)
    expect(text[0]?.left).toBeCloseTo((64 + 9.6) / 1280, 2)
    expect(await wordsOn(pages, 9)).toEqual([])
  })

  it('is painted as it looks, its words where they are said', async () => {
    const pages = await opened({ title: 'Results' })
    const canvas = await pages.paint(0, 1, unhurried())
    expect(sizeOf(canvas)).toEqual({ width: 1280, height: 720 })
    expect(colourAt(canvas, 2, 2)).toBe('#ffffff')
    const [title] = await pages.text(0)
    const line = { x: Math.round((title?.left ?? 0) * 1280), y: Math.round((title?.top ?? 0) * 720), width: 140, height: 70 }
    expect(inkIn(canvas, line)).toBeGreaterThan(500)
    expect(inkIn(canvas, { ...line, y: 500 })).toBe(0)
    expect(sizeOf(await pages.paint(0, 2, unhurried()))).toEqual({ width: 2560, height: 1440 })
    // As fine as a 4K screen, and no finer.
    expect(sizeOf(await pages.paint(0, 8, unhurried()))).toEqual({ width: 3840, height: 2160 })
    await expect(pages.paint(9, 1, unhurried())).resolves.toBeNull()
  })

  it('leads out of it, and to a slide of it', async () => {
    const pages = await opened(
      { title: 'Out', link: 'https://example.com/deck' },
      { title: 'On', link: 1 },
      { title: 'File', link: 'file:///etc/passwd' },
      { title: 'None' },
    )
    expect((await pages.text(0))[0]?.link).toEqual({ kind: 'external', url: 'https://example.com/deck' })
    const on = (await pages.text(1))[0]?.link
    expect(on).toEqual({ kind: 'internal', bookmark: '0' })
    expect(await pages.find('0')).toEqual({ index: 0, top: 0 })
    expect([(await pages.text(2))[0]?.link, (await pages.text(3))[0]?.link]).toEqual([undefined, undefined])
    for (const nowhere of ['end', '-1', '1.5']) expect(await pages.find(nowhere), nowhere).toBeNull()
  })

  it('has the words of its tables and charts', async () => {
    const pages = await opened(
      {
        title: 'Team',
        table: [
          ['Name', 'Role'],
          ['Ada', 'Lead'],
        ],
      },
      { title: 'Growth', bars: { Spring: 2, Summer: 5 } },
    )
    expect(await wordsOn(pages, 0)).toEqual(['Team', 'Name', 'Role', 'Ada', 'Lead'])
    expect(await wordsOn(pages, 1)).toEqual(expect.arrayContaining(['Growth', 'Spring', 'Summer']))
    for (const index of [0, 1])
      expect(inkIn(await pages.paint(index, 1, unhurried()), { x: 64, y: 200, width: 640, height: 360 })).toBeGreaterThan(200)
  })

  it('turns the words of a box that is turned', async () => {
    const pages = await opened({ title: 'Turned', turned: 90 })
    const [span] = await pages.text(0)
    expect(span?.transform).toContain(`rotate(${Math.PI / 2}rad)`)
    // It stands on its middle, so its words run down the middle of the slide.
    expect(span?.left).toBeGreaterThan(0.4)
    expect(span?.left).toBeLessThan(0.6)
  })

  it('draws the fonts and scripts it names by the app’s own faces', async () => {
    const said = { title: 'Merged', bold: true as const, font: 'Georgia', lines: ['漢字', 'かな', '한국', 'שלום', 'سلام', '🏃'] }
    const pages = await opened(said, { title: 'Plain', font: 'No Such Family' })
    expect(await wordsOn(pages, 0)).toEqual(['Merged', ...said.lines])
    const canvas = await pages.paint(0, 1, unhurried())
    expect(inkIn(canvas, { x: 64, y: 48, width: 400, height: 126 })).toBeGreaterThan(500)
    expect(await wordsOn(pages, 1)).toEqual(['Plain'])
  })
})

describe("a deck's pictures", () => {
  it('are painted in their place, however large they are kept', async () => {
    const pages = await opened(
      { title: 'Small', picture: { ...(await photo(40, 20, '#cc0000')), width: 400, height: 200 } },
      { title: 'Large', picture: { ...(await photo(3000, 1000, '#00cc00')), width: 400, height: 200 } },
    )
    expect(colourAt(await pages.paint(0, 1, unhurried()), at.x + 200, at.y + 100)).toBe('#cc0000')
    expect(colourAt(await pages.paint(1, 1, unhurried()), at.x + 200, at.y + 100)).toBe('#00cc00')
    // Painted again, it is the one decoded before.
    expect(colourAt(await pages.paint(0, 2, unhurried()), (at.x + 200) * 2, (at.y + 100) * 2)).toBe('#cc0000')
  })

  it('are painted at once where the window draws them, and again finer as the slide is seen larger', async () => {
    const pages = await opened({ title: 'Drawn', picture: { kind: 'svg', bytes: svg('#7a3ff0', 200, 100), width: 400, height: 200 } })
    const drawn = vi.spyOn(globalThis, 'createImageBitmap')
    for (const density of [1, 2, 1])
      expect(colourAt(await pages.paint(0, density, unhurried()), (at.x + 200) * density, (at.y + 100) * density)).toBe('#7a3ff0')
    // Once for each time it was seen larger than before.
    expect(drawn.mock.calls.map(([, options]) => (options as ImageBitmapOptions).resizeWidth)).toEqual([400, 800])
    drawn.mockRestore()
  })

  it('fill a box over and over, at their own size', async () => {
    const canvas = createCanvas(20, 20)
    const context = canvas.getContext('2d')
    context.fillStyle = '#cc0000'
    context.fillRect(0, 0, 10, 20)
    context.fillStyle = '#0000cc'
    context.fillRect(10, 0, 10, 20)
    const striped = { kind: 'png' as const, bytes: new Uint8Array(await canvas.encode('png')) }
    const pages = await opened(
      { title: 'Stripes', picture: { ...striped, width: 400, height: 200, repeated: true } },
      { title: 'Drawn', picture: { kind: 'svg', bytes: svg('#7a3ff0', 5000, 5000), width: 400, height: 200, repeated: true } },
      { title: 'Broken', picture: { kind: 'png', bytes: 'nothing', width: 400, height: 200, repeated: true } },
    )
    const painted = await pages.paint(0, 1, unhurried())
    const colours = new Set(Array.from({ length: 80 }, (_, x) => colourAt(painted, at.x + 100 + x, at.y + 100)))
    expect(colours).toContain('#cc0000')
    expect(colours).toContain('#0000cc')
    expect(colourAt(await pages.paint(1, 1, unhurried()), at.x + 200, at.y + 100)).toBe('#7a3ff0')
    expect(await pages.paint(2, 1, unhurried())).not.toBeNull()
  })

  it('leave the rest of the slide as it is where they don’t read', async () => {
    const pages = await opened(
      { title: 'Broken', picture: { kind: 'png', bytes: 'not a picture', width: 400, height: 200 } },
      { title: 'Broken', picture: { kind: 'svg', bytes: '<svg', width: 400, height: 200 } },
    )
    for (const index of [0, 1]) {
      const canvas = await pages.paint(index, 1, unhurried())
      expect(inkIn(canvas, { x: 64, y: 48, width: 300, height: 126 })).toBeGreaterThan(500)
    }
  })

  it('cast their shadows, up to what a slide can draw in time', async () => {
    const picture = await photo(40, 20, '#cc0000')
    const pages = await opened(
      { title: 'Shadow', picture: { ...picture, width: 400, height: 200, shadow: true } },
      // Each as large as the slide, under a table and a chart.
      { title: 'Vast', picture: { ...picture, width: 1280, height: 720, shadow: 20 }, table: [['Cell']], bars: { Spring: 2 } },
    )
    const canvas = await pages.paint(0, 1, unhurried())
    expect(colourAt(canvas, at.x + 200, at.y + 100)).toBe('#cc0000')
    expect(colourAt(canvas, at.x + 415, at.y + 190)).not.toBe('#ffffff')
    expect(colourAt(await pages.paint(1, 1, unhurried()), 1200, 700)).toBe('#cc0000')
  })

  it('are let go past what a deck may hold of them, those not seen for longest first', async () => {
    const pictures = await Promise.all(
      ['#cc0000', '#00cc00', '#0000cc', '#cccc00', '#00cccc', '#cc00cc'].map((colour) => photo(2560, 2560, colour)),
    )
    const pages = await opened(
      ...pictures.map((picture, index) => ({ title: `${index}`, picture: { ...picture, width: 200, height: 200 } })),
    )
    const decoded = vi.spyOn(globalThis, 'createImageBitmap')
    const paint = async (index: number) => colourAt(await pages.paint(index, 1, unhurried()), at.x + 100, at.y + 100)
    for (const [index] of pictures.entries()) await paint(index)
    expect(decoded).toHaveBeenCalledTimes(6)
    expect(await paint(5)).toBe('#cc00cc')
    expect(decoded).toHaveBeenCalledTimes(6)
    expect(await paint(0)).toBe('#cc0000')
    expect(decoded).toHaveBeenCalledTimes(7)
    decoded.mockRestore()
  })

  it('wait for no slide that has gone from sight', async () => {
    const pages = await opened(
      { title: 'One', picture: { ...(await photo(40, 20, '#cc0000')), width: 400, height: 200 } },
      { title: 'Two', picture: { ...(await photo(40, 20, '#00cc00')), width: 400, height: 200 } },
    )
    const away = new AbortController()
    const decode = globalThis.createImageBitmap
    const decoded = vi.spyOn(globalThis, 'createImageBitmap').mockImplementationOnce(async (...input: ReadonlyArray<unknown>) => {
      away.abort()
      await new Promise((resolve) => setImmediate(resolve))
      return decode(...(input as Parameters<typeof decode>))
    })
    await expect(pages.paint(0, 1, away.signal)).rejects.toThrow()
    expect(colourAt(await pages.paint(1, 1, unhurried()), at.x + 200, at.y + 100)).toBe('#00cc00')
    expect(colourAt(await pages.paint(0, 1, unhurried()), at.x + 200, at.y + 100)).toBe('#cc0000')
    decoded.mockRestore()
  })
})

describe('a deck that does not open', () => {
  it.each([
    ['damaged', 'is no zip', new TextEncoder().encode('Only words.'.repeat(10)), 0],
    ['password', 'is locked', new Uint8Array([0xd0, 0xcf, 0x11, 0xe0, ...Array<number>(600).fill(0)]), 0],
    ['damaged', 'holds no deck', zip({ 'readme.txt': 'Nothing here' }), 1],
  ])('is %s where it %s', async (failure, _, file, started) => {
    const { serve, workers, running } = app()
    expect(await openSlides(serve('a.pptx', file), unhurried()).catch(failureOf)).toBe(failure)
    expect([workers.length, running()]).toEqual([started, 0])
  })

  it('is too large where it is more than its engine holds, and never asked for', async () => {
    const { serve, asked } = app()
    const file = { ...serve('a.pptx', pptx([{ title: 'One' }])), bytes: SLIDES_BYTES + 1 }
    expect(await openSlides(file, unhurried()).catch(failureOf)).toBe('too-large')
    expect(asked).toEqual([])
  })
})

it('stops its worker as it closes', async () => {
  const { serve, running } = app()
  const pages = await openSlides(serve('a.pptx', pptx([{ title: 'One' }])), unhurried())
  expect(running()).toBe(1)
  pages.close()
  expect(running()).toBe(0)
  await expect(pages.text(0)).rejects.toBeInstanceOf(WorkerClosedError)
})
