import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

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

const frames = (electronApp: ElectronApplication) => inCanvas<number>(electronApp, 'document.querySelectorAll("iframe").length')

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
  await expect.poll(() => frames(electronApp)).toBe(3)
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
    await pressControl(electronApp, '^3×')
    expect(pngSize(await arrives('Pick the class@3x.png'))).toEqual({ width: 1320, height: 2868 })
    // At its own size, and twice it.
    await menuOf(electronApp, 1, 'Pick the class')
    await pressControl(electronApp, '^1× · Its own size')
    expect(pngSize(await arrives('Pick the class.png'))).toEqual({ width: 440, height: 956 })
    await menuOf(electronApp, 0, 'Give a class')
    await pressControl(electronApp, '^2×')
    expect(pngSize(await arrives('Give a class@2x.png'))).toEqual({ width: 880, height: 1912 })

    // A JPG, at each size; the format chosen stays for the next board.
    await menuOf(electronApp, 2, 'Sent')
    await pressControl(electronApp, '^JPG$')
    await expect
      .poll(() => inCanvas<string>(electronApp, `document.querySelector('[role="menuitemradio"][aria-checked="true"]')?.textContent ?? ''`))
      .toBe('JPG')
    await pressControl(electronApp, '^1× · Its own size')
    expect(jpgSize(await arrives('Sent.jpg'))).toEqual({ width: 440, height: 956 })
    for (const [scale, size] of [
      ['2×', { width: 880, height: 1912 }],
      ['3×', { width: 1320, height: 2868 }],
    ] as const) {
      await menuOf(electronApp, 2, 'Sent')
      await pressControl(electronApp, `^${scale}`)
      expect(jpgSize(await arrives(`Sent@${scale[0]}x.jpg`))).toEqual(size)
    }

    // A PDF, a page at the board's own size (440 × 956 px, as 330 × 717 pt).
    await menuOf(electronApp, 0, 'Give a class')
    await pressControl(electronApp, '^PDF$')
    await expect.poll(() => menuSays(electronApp)).toMatch(/PDF, at its own size\s*440 × 956/)
    await pressControl(electronApp, '^PDF, at its own size')
    const pdf = await arrives('Give a class.pdf')
    expect(pagesOf(pdf)).toBe(1)
    expect(pdf.toString('latin1')).toMatch(/\/MediaBox\s*\[\s*0 0 330(?:\.\d+)? 717(?:\.\d+)?\s*\]/)

    // An SVG board downloads as its own file too, or as a drawing.
    await pressControl(electronApp, '^Pages: ')
    await pressControl(electronApp, '^Marks')
    await expect.poll(() => frames(electronApp)).toBe(1)
    await menuOf(electronApp, 0, 'Mark')
    await pressControl(electronApp, '^SVG$')
    await pressControl(electronApp, '^Its SVG, as drawn')
    expect((await arrives('Mark.svg')).toString('utf8')).toMatch(/^<svg [^>]*width="512"/)
    await menuOf(electronApp, 0, 'Mark')
    await pressControl(electronApp, '^PNG$')
    await pressControl(electronApp, '^2×')
    expect(pngSize(await arrives('Mark@2x.png'))).toEqual({ width: 1024, height: 1024 })

    // The button never gets in the way of pointing at a part of a board.
    await pressControl(electronApp, '^Pages: ')
    await pressControl(electronApp, '^Screenshots')
    await expect.poll(() => frames(electronApp)).toBe(3)
    await expect
      .poll(() =>
        inCanvas<boolean>(electronApp, `document.querySelector('iframe')?.contentDocument?.querySelector('[data-part="go"]') != null`),
      )
      .toBe(true)
    const go = await inCanvas<{ readonly x: number; readonly y: number }>(
      electronApp,
      `(() => {
        const frame = document.querySelector('iframe')
        const inner = frame.contentDocument.querySelector('[data-part="go"]').getBoundingClientRect()
        const outer = frame.getBoundingClientRect()
        const scale = outer.width / frame.offsetWidth
        return { x: outer.left + (inner.left + inner.width / 2) * scale, y: outer.top + (inner.top + inner.height / 2) * scale }
      })()`,
    )
    await pressIn(electronApp, go)
    await expect(page.getByRole('textbox', { name: 'Comment on button.go' })).toBeVisible()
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
