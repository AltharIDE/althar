import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { inflateSync } from 'node:zlib'

import { STORE_BANDS, STORE_MARK } from '@althar/provider-adapters/testing'

import { type ElectronApplication, expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { canvasView, inCanvas, pressIn, shoot } from './canvasViews'
import { launch, openFirstProject, say, shown, startTask, toConversation } from './support'

/*
 * One board of a canvas of boards, downloaded on its own (ADR-104), in a real
 * window with the fake agents. A lead lays out store screenshots, phone
 * screens at the store's points, and the app's mark as an SVG. The board
 * under the pointer has a small download button over its top right, at the
 * end of its name; its menu chooses the format and the size, and each
 * downloads that board alone at exactly the pixels it says: 3× of a 440 × 956
 * screen is the store's 1320 × 2868. Pointing at a part of a board goes on as
 * before. The screenshots it takes are this change's evidence
 * (test-results/board-download-*.png).
 */

/**
 * How many boards the view shows with their own pages loaded. Using the boards, the pointer over one is heard by its page
 * from then on: moved over it before, it is lost on the blank page a frame starts with.
 */
const loadedBoards = (electronApp: ElectronApplication) =>
  inCanvas<number>(
    electronApp,
    `[...document.querySelectorAll('iframe')].filter((one) => {
      const page = one.contentDocument
      return page !== null && page.URL !== 'about:blank' && page.readyState === 'complete'
    }).length`,
  )

/** The middle of a board's frame, in the view's pixels. */
const boardAt = (electronApp: ElectronApplication, index: number) =>
  inCanvas<{ readonly x: number; readonly y: number }>(
    electronApp,
    `(() => {
      const box = document.querySelectorAll('.althar-board')[${index}].getBoundingClientRect()
      return { x: box.left + box.width / 2, y: box.top + box.height / 2 }
    })()`,
  )

/** The middle of a control floating over the boards (or of an item of a menu it opened), by its name, in the view's pixels. */
const controlAt = (electronApp: ElectronApplication, name: string) =>
  inCanvas<{ readonly x: number; readonly y: number } | null>(
    electronApp,
    `(() => {
      const want = new RegExp(${JSON.stringify(name)})
      const all = [...document.querySelectorAll('button, [role="radio"], [role="menuitemradio"], [role="menuitem"]')]
      const one = all.find((el) => want.test(el.getAttribute('aria-label') ?? '') || want.test(el.textContent ?? ''))
      if (one === undefined || one.getAttribute('aria-disabled') === 'true' || one.disabled) return null
      const box = one.getBoundingClientRect()
      return { x: box.left + box.width / 2, y: box.top + box.height / 2 }
    })()`,
  )

const pressControl = async (electronApp: ElectronApplication, name: string) => {
  await expect.poll(() => controlAt(electronApp, name)).not.toBeNull()
  const at = await controlAt(electronApp, name)
  if (at !== null) await pressIn(electronApp, at)
}

/** The pointer moved over the view, as the person's mouse moves it. */
const hoverIn = (electronApp: ElectronApplication, at: { readonly x: number; readonly y: number }) =>
  electronApp.evaluate(({ webContents }, point) => {
    const contents = webContents.getAllWebContents().find((one) => one.getURL().startsWith('althar-canvas://'))
    if (contents === undefined) throw new Error('No canvas view.')
    contents.sendInputEvent({ type: 'mouseMove', x: Math.round(point.x), y: Math.round(point.y) })
  }, at)

/** What the open menu over the boards says, row by row. */
const menuSays = (electronApp: ElectronApplication) =>
  inCanvas<string>(electronApp, `document.querySelector('[role="menu"]')?.innerText ?? ''`)

const pngSize = (bytes: Buffer) => ({ width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) })

/** A JPEG's size, from its frame's header. */
const jpgSize = (bytes: Buffer) => {
  expect(bytes.readUInt16BE(0)).toBe(0xffd8)
  let at = 2
  while (at < bytes.length) {
    const marker = bytes.readUInt16BE(at)
    if (marker >= 0xffc0 && marker <= 0xffc2) return { width: bytes.readUInt16BE(at + 7), height: bytes.readUInt16BE(at + 5) }
    at += 2 + bytes.readUInt16BE(at + 2)
  }
  throw new Error('No frame in the JPEG.')
}

type Rgb = readonly [number, number, number]
const rgbOf = (hex: string): Rgb => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)) as unknown as Rgb
const near = (a: Rgb, b: Rgb, by = 8) => a.every((one, i) => Math.abs(one - (b[i] ?? 0)) <= by)

/** The colour of a pixel of a PNG or JPEG, as Electron decodes it. */
const colourAt = (electronApp: ElectronApplication, bytes: Buffer, x: number, y: number) =>
  electronApp.evaluate(
    ({ nativeImage }, { data, x, y }) => {
      const image = nativeImage.createFromBuffer(Buffer.from(data, 'base64'))
      const { width } = image.getSize()
      const pixels = image.toBitmap()
      const at = (y * width + x) * 4
      return [pixels[at + 2], pixels[at + 1], pixels[at]] as const
    },
    { data: bytes.toString('base64'), x, y },
  ) as Promise<Rgb>

/** A store screen's drawing is that screen's: its own band of colour along its foot, at whatever scale it was drawn. */
const isScreen = async (electronApp: ElectronApplication, bytes: Buffer, size: { width: number; height: number }, band: string) =>
  near(await colourAt(electronApp, bytes, Math.round(size.width / 2), size.height - Math.round((size.height / 956) * 10)), rgbOf(band))

/** The fill colours a PDF's pages paint with, from its content streams. */
const fillsOf = (pdf: Buffer): ReadonlyArray<Rgb> => {
  const text = pdf.toString('latin1')
  const streams = [...text.matchAll(/stream\r?\n/g)].flatMap((found) => {
    const from = (found.index ?? 0) + found[0].length
    const to = text.indexOf('endstream', from)
    try {
      return [inflateSync(pdf.subarray(from, to)).toString('latin1')]
    } catch {
      return [text.slice(from, to)]
    }
  })
  return streams.flatMap((one) =>
    [...one.matchAll(/([\d.]+) ([\d.]+) ([\d.]+) rg/g)].map(
      (m) => [m[1], m[2], m[3]].map((v) => Math.round(Number(v) * 255)) as unknown as Rgb,
    ),
  )
}

const pagesOf = (bytes: Buffer) => (bytes.toString('latin1').match(/\/Type\s*\/Page(?![s\w])/g) ?? []).length

/** The system's save dialog, answered with the name it offered, in a folder of the test's; what it offered is kept. */
const savingInto = async (electronApp: ElectronApplication) => {
  const into = mkdtempSync(join(tmpdir(), 'althar-board-download-'))
  await electronApp.evaluate(({ dialog }, folder) => {
    dialog.showSaveDialog = (async (_window: unknown, options: Electron.SaveDialogOptions) => {
      const offered = (options.defaultPath ?? 'download').split(/[\\/]/).at(-1) ?? 'download'
      return { canceled: false, filePath: `${folder}/${offered}` }
    }) as never
  }, into)
  return into
}

const open = async (home: string, scheme?: 'system') => {
  mkdirSync(join(home, 'Projects'), { recursive: true })
  const launched = await launch(home, {}, scheme === undefined ? undefined : { scheme })
  const { electronApp, page } = launched
  await electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.setSize(1440, 900))
  await openFirstProject(electronApp, page, repository(join(home, 'Projects')))
  await startTask(page, 'Store screens')
  await expect(page.getByText('Ready', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: /Open task/ }).click()
  await toConversation(page)
  await say(page, 'Lay out the store screenshots. [lead:canvas-store]')
  await expect(shown(page, /^canvas_publish: Published store-screens v1/)).toBeVisible()
  const panel = page.getByRole('complementary', { name: 'Store screens' })
  await expect(panel).toBeVisible()
  await expect.poll(async () => (await canvasView(electronApp))?.address).toMatch(/\/v1\/\.althar\/boards\.html$/)
  await expect.poll(() => loadedBoards(electronApp)).toBe(3)
  return { ...launched, panel }
}

/** Opens the download menu of a board: the pointer over it, then on its button. */
const menuOf = async (electronApp: ElectronApplication, index: number, name: string) => {
  await hoverIn(electronApp, await boardAt(electronApp, index))
  await pressControl(electronApp, `^Download ${name}$`)
  await expect.poll(() => menuSays(electronApp)).toContain('Format')
}

test('one board downloads on its own, in each format and size, at exactly the pixels chosen', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, panel } = await open(home)
  try {
    // No board under the pointer, no button.
    await expect.poll(() => controlAt(electronApp, '^Download ')).toBeNull()
    // The board under the pointer has one, over its top right, beside its name: never on the board.
    await hoverIn(electronApp, await boardAt(electronApp, 1))
    await expect.poll(() => controlAt(electronApp, '^Download Pick the class$')).not.toBeNull()
    const placed = await inCanvas<{ readonly button: DOMRect; readonly board: DOMRect }>(
      electronApp,
      `(() => ({
        button: document.querySelector('[aria-label="Download Pick the class"]').getBoundingClientRect().toJSON(),
        board: document.querySelectorAll('.althar-board')[1].getBoundingClientRect().toJSON(),
      }))()`,
    )
    expect(placed.button.bottom).toBeLessThanOrEqual(placed.board.top)
    expect(Math.abs(placed.button.right - placed.board.right)).toBeLessThan(4)
    // Only the one board's.
    expect(await controlAt(electronApp, '^Download Give a class$')).toBeNull()
    await shoot(page, electronApp, panel, 'test-results/board-download-hover.png')

    // Its menu: the format, and each size with its pixels, the store's 1320 × 2868 among them.
    await pressControl(electronApp, '^Download Pick the class$')
    await expect.poll(() => menuSays(electronApp)).toMatch(/PNG[\s\S]*JPG[\s\S]*PDF/)
    const said = await menuSays(electronApp)
    expect(said).not.toContain('SVG')
    expect(said).toMatch(/1× · Its own size\s*440 × 956/)
    expect(said).toMatch(/2×\s*880 × 1912/)
    expect(said).toMatch(/3×\s*1320 × 2868/)
    await shoot(page, electronApp, panel, 'test-results/board-download-menu.png')

    const into = await savingInto(electronApp)
    const saved = (name: string) => join(into, name)
    const arrives = async (name: string) => {
      await expect.poll(() => readdirSync(into)).toContain(name)
      // The button is done drawing: not busy any more.
      await expect.poll(() => controlAt(electronApp, '^Downloading')).toBeNull()
      return readFileSync(saved(name))
    }

    // A PNG at three times its size: the store's own pixels, named as designers name them.
    // Each is that board's own drawing, not another of its size: its band of colour is there.
    await pressControl(electronApp, '^3×')
    const pick3 = await arrives('Pick the class@3x.png')
    expect(pngSize(pick3)).toEqual({ width: 1320, height: 2868 })
    expect(await isScreen(electronApp, pick3, pngSize(pick3), STORE_BANDS.pick)).toBe(true)
    // At its own size, and twice it.
    await menuOf(electronApp, 1, 'Pick the class')
    await pressControl(electronApp, '^1× · Its own size')
    const pick1 = await arrives('Pick the class.png')
    expect(pngSize(pick1)).toEqual({ width: 440, height: 956 })
    expect(await isScreen(electronApp, pick1, pngSize(pick1), STORE_BANDS.pick)).toBe(true)
    await menuOf(electronApp, 0, 'Give a class')
    await pressControl(electronApp, '^2×')
    const give2 = await arrives('Give a class@2x.png')
    expect(pngSize(give2)).toEqual({ width: 880, height: 1912 })
    expect(await isScreen(electronApp, give2, pngSize(give2), STORE_BANDS.give)).toBe(true)
    expect(await isScreen(electronApp, give2, pngSize(give2), STORE_BANDS.pick)).toBe(false)

    // A JPG, at each size; the format chosen stays for the next board.
    await menuOf(electronApp, 2, 'Sent')
    await pressControl(electronApp, '^JPG$')
    await expect
      .poll(() => inCanvas<string>(electronApp, `document.querySelector('[role="menuitemradio"][aria-checked="true"]')?.textContent ?? ''`))
      .toBe('JPG')
    await pressControl(electronApp, '^1× · Its own size')
    const sent1 = await arrives('Sent.jpg')
    expect(jpgSize(sent1)).toEqual({ width: 440, height: 956 })
    expect(await isScreen(electronApp, sent1, jpgSize(sent1), STORE_BANDS.sent)).toBe(true)
    for (const [scale, size] of [
      ['2×', { width: 880, height: 1912 }],
      ['3×', { width: 1320, height: 2868 }],
    ] as const) {
      await menuOf(electronApp, 2, 'Sent')
      await pressControl(electronApp, `^${scale}`)
      const sent = await arrives(`Sent@${scale[0]}x.jpg`)
      expect(jpgSize(sent)).toEqual(size)
      expect(await isScreen(electronApp, sent, size, STORE_BANDS.sent)).toBe(true)
    }

    // A PDF, a page at the board's own size (440 × 956 px, as 330 × 717 pt).
    await menuOf(electronApp, 0, 'Give a class')
    await pressControl(electronApp, '^PDF$')
    await expect.poll(() => menuSays(electronApp)).toMatch(/PDF, at its own size\s*440 × 956/)
    await pressControl(electronApp, '^PDF, at its own size')
    const pdf = await arrives('Give a class.pdf')
    expect(pagesOf(pdf)).toBe(1)
    expect(pdf.toString('latin1')).toMatch(/\/MediaBox\s*\[\s*0 0 330(?:\.\d+)? 717(?:\.\d+)?\s*\]/)
    // It paints that board's band, and neither of the others'.
    const fills = fillsOf(pdf)
    expect(fills.some((one) => near(one, rgbOf(STORE_BANDS.give), 3))).toBe(true)
    expect(fills.some((one) => near(one, rgbOf(STORE_BANDS.pick), 3) || near(one, rgbOf(STORE_BANDS.sent), 3))).toBe(false)

    // An SVG board downloads as its own file too, or as a drawing.
    await pressControl(electronApp, '^Pages: ')
    await pressControl(electronApp, '^Marks')
    await expect.poll(() => loadedBoards(electronApp)).toBe(1)
    await menuOf(electronApp, 0, 'Mark')
    await pressControl(electronApp, '^SVG$')
    await pressControl(electronApp, '^Its SVG, as drawn')
    expect((await arrives('Mark.svg')).equals(Buffer.from(STORE_MARK, 'utf8'))).toBe(true)
    await menuOf(electronApp, 0, 'Mark')
    await pressControl(electronApp, '^PNG$')
    await pressControl(electronApp, '^2×')
    const mark = await arrives('Mark@2x.png')
    expect(pngSize(mark)).toEqual({ width: 1024, height: 1024 })
    // The mark's own drawing, on the later page: its ground in the middle, its ring above it.
    expect(near(await colourAt(electronApp, mark, 512, 512), rgbOf('#2b211b'))).toBe(true)
    expect(near(await colourAt(electronApp, mark, 512, 240), rgbOf('#f6f1ea'))).toBe(true)

    // Using the boards, the pointer over a board is the board's page's, and the button follows it all the same, from one
    // board's page straight into the next.
    await pressControl(electronApp, '^Pages: ')
    await pressControl(electronApp, '^Screenshots')
    await expect.poll(() => loadedBoards(electronApp)).toBe(3)
    await pressControl(electronApp, '^Use the boards')
    await hoverIn(electronApp, await boardAt(electronApp, 2))
    await expect.poll(() => controlAt(electronApp, '^Download Sent$')).not.toBeNull()
    await hoverIn(electronApp, await boardAt(electronApp, 1))
    await expect.poll(() => controlAt(electronApp, '^Download Pick the class$')).not.toBeNull()
    expect(await controlAt(electronApp, '^Download Sent$')).toBeNull()
    await pressControl(electronApp, '^Point at a part')

    // With a board's top near the top of the view, where its name has no room, the button goes beside it, never on a
    // board: a press in the board's top right corner points at what is there.
    // Moved by scrolling until the first board's top is 12 pixels down and its right edge between the floating controls.
    const edgeOf = () =>
      inCanvas<{ readonly right: number; readonly top: number }>(
        electronApp,
        `(() => { const r = document.querySelectorAll('.althar-board')[0].getBoundingClientRect(); return { right: r.right, top: r.top } })()`,
      )
    const edge = await edgeOf()
    const by = { x: Math.round(290 - edge.right), y: Math.round(12 - edge.top) }
    await electronApp.evaluate(async ({ webContents }, by) => {
      const contents = webContents.getAllWebContents().find((one) => one.getURL().startsWith('althar-canvas://'))
      if (contents === undefined) throw new Error('No canvas view.')
      const from = { x: 300, y: 400 }
      const to = { x: from.x + by.x, y: from.y + by.y }
      const frame = () => contents.executeJavaScript('new Promise((done) => requestAnimationFrame(() => done(true)))')
      contents.sendInputEvent({ type: 'mouseMove', ...from })
      contents.sendInputEvent({ type: 'mouseDown', ...from, globalX: from.x, globalY: from.y, button: 'middle', clickCount: 1 })
      await frame()
      contents.sendInputEvent({ type: 'mouseMove', ...to, globalX: to.x, globalY: to.y, button: 'middle', modifiers: ['middlebuttondown'] })
      await frame()
      contents.sendInputEvent({ type: 'mouseUp', ...to, globalX: to.x, globalY: to.y, button: 'middle', clickCount: 1 })
      await frame()
    }, by)
    await expect
      .poll(async () => {
        const now = await edgeOf()
        return Math.abs(now.top - 12) <= 2 && Math.abs(now.right - 290) <= 2
      })
      .toBe(true)
    await hoverIn(electronApp, await boardAt(electronApp, 0))
    await expect.poll(() => controlAt(electronApp, '^Download Give a class$')).not.toBeNull()
    const clear = await inCanvas<boolean>(
      electronApp,
      `(() => {
        const b = document.querySelector('[aria-label="Download Give a class"]').getBoundingClientRect()
        return [...document.querySelectorAll('.althar-board')].every((one) => {
          const r = one.getBoundingClientRect()
          return b.right <= r.left || b.left >= r.right || b.bottom <= r.top || b.top >= r.bottom
        })
      })()`,
    )
    expect(clear).toBe(true)
    const corner = await inCanvas<{ readonly x: number; readonly y: number }>(
      electronApp,
      `(() => {
        const r = document.querySelectorAll('.althar-board')[0].getBoundingClientRect()
        return { x: r.right - 6, y: r.top + 10 }
      })()`,
    )
    await pressIn(electronApp, corner)
    await expect(page.getByRole('textbox', { name: /^Comment on / })).toBeVisible()
  } finally {
    await electronApp.close()
  }
})

test('one board’s download button and menu, in dark', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'dark' }))
  const { electronApp, page, panel } = await open(home, 'system')
  try {
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await hoverIn(electronApp, await boardAt(electronApp, 1))
    await expect.poll(() => controlAt(electronApp, '^Download Pick the class$')).not.toBeNull()
    await shoot(page, electronApp, panel, 'test-results/board-download-dark-hover.png')
    await pressControl(electronApp, '^Download Pick the class$')
    await expect.poll(() => menuSays(electronApp)).toContain('3×')
    await shoot(page, electronApp, panel, 'test-results/board-download-dark-menu.png')
  } finally {
    await electronApp.close()
  }
})
