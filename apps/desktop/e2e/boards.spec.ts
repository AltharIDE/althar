import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type ElectronApplication, expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { canvasView, inCanvas, pressIn, shoot } from './canvasViews'
import { launch, openFirstProject, say, shown, startTask, toConversation } from './support'

/*
 * A canvas of boards (ADR-104), in a real window with the fake agents. Asked
 * for boards, a task's lead lays out designs on two pages; the canvas opens
 * beside its conversation on Althar's ground: every board of a page side by
 * side, one board at a time with a step through them, and every page at
 * once, from the controls floating over its boards, which the ground draws
 * in the canvas's own page. The person points at a part of a
 * board and says what to change; the comment waits in the composer with the
 * part, its board and its page, and is a pin on the part. On tall boards, a
 * drag with the middle button, or with Space held, moves around from wherever
 * it starts and presses nothing there. The screenshots it
 * takes are this change's evidence (test-results/boards-*.png).
 */

/** A part of the first board of the page shown, its middle in the view's pixels, as the ground has laid it out and scaled it. */
const partOf = (electronApp: ElectronApplication, part: string, board = 0) =>
  inCanvas<{ readonly x: number; readonly y: number }>(
    electronApp,
    `(() => {
      const frame = document.querySelectorAll('iframe')[${board}]
      const inner = frame.contentDocument.querySelector('[data-part="${part}"]').getBoundingClientRect()
      const outer = frame.getBoundingClientRect()
      const scale = outer.width / frame.offsetWidth
      return { x: outer.left + (inner.left + inner.width / 2) * scale, y: outer.top + (inner.top + inner.height / 2) * scale }
    })()`,
  )

/** The PNGs under a folder, by their paths, in order. */
const pngsIn = (folder: string): ReadonlyArray<string> =>
  readdirSync(folder, { recursive: true, encoding: 'utf8' })
    .filter((one) => one.endsWith('.png'))
    .map((one) => join(folder, one))
    .toSorted()

/** A PNG's size, from its header. */
const sizeOf = (path: string) => {
  const bytes = readFileSync(path)
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) }
}

/** How many pages a PDF has: its page objects, not its page tree. */
const pagesOf = (bytes: Buffer) => (bytes.toString('latin1').match(/\/Type\s*\/Page(?![s\w])/g) ?? []).length

const frames = (electronApp: ElectronApplication) => inCanvas<number>(electronApp, 'document.querySelectorAll("iframe").length')

/** The middle of a control floating over the boards (or of an item of a menu it opened), by its name, in the view's pixels. */
const controlAt = (electronApp: ElectronApplication, name: string) =>
  inCanvas<{ readonly x: number; readonly y: number } | null>(
    electronApp,
    `(() => {
      const want = new RegExp(${JSON.stringify(name)})
      const all = [...document.querySelectorAll('button, [role="radio"], [role="menuitemradio"], [role="menuitem"]')]
      const one = all.find((el) => want.test(el.getAttribute('aria-label') ?? '') || want.test(el.textContent ?? ''))
      if (one === undefined) return null
      const box = one.getBoundingClientRect()
      return { x: box.left + box.width / 2, y: box.top + box.height / 2 }
    })()`,
  )

/** Presses a control over the boards, as the person's mouse does. */
const pressControl = async (electronApp: ElectronApplication, name: string) => {
  await expect.poll(() => controlAt(electronApp, name)).not.toBeNull()
  const at = await controlAt(electronApp, name)
  if (at !== null) await pressIn(electronApp, at)
}

/** What the controls over the boards say. */
const controlsSay = (electronApp: ElectronApplication) =>
  inCanvas<string>(electronApp, `document.querySelector('.althar-controls')?.innerText ?? ''`)

const open = async (
  home: string,
  size = { width: 1440, height: 900 },
  scheme?: 'system',
  asked = { tag: 'canvas-boards', name: 'gift-a-class', title: 'Gift a class', frames: 4 },
) => {
  const projects = join(home, 'Projects')
  mkdirSync(projects, { recursive: true })
  const launched = await launch(home, {}, scheme === undefined ? undefined : { scheme })
  const { electronApp, page } = launched
  await electronApp.evaluate(({ BrowserWindow }, { width, height }) => BrowserWindow.getAllWindows()[0]?.setSize(width, height), size)
  await openFirstProject(electronApp, page, repository(projects))
  await startTask(page, 'Gift a class')
  await expect(page.getByText('Ready', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: /Open task/ }).click()
  await toConversation(page)
  await say(page, `Lay out the gift directions. [lead:${asked.tag}]`)
  await expect(shown(page, new RegExp(`^canvas_publish: Published ${asked.name} v1`))).toBeVisible()
  const panel = page.getByRole('complementary', { name: asked.title })
  await expect(panel).toBeVisible()
  await expect.poll(async () => (await canvasView(electronApp))?.address).toMatch(/\/v1\/\.althar\/boards\.html$/)
  await expect.poll(() => frames(electronApp)).toBe(asked.frames)
  // Every board is drawn from the canvas's own page, its stylesheet beside it.
  await expect
    .poll(() =>
      inCanvas<boolean>(
        electronApp,
        '[...document.querySelectorAll("iframe")].every((f) => f.contentDocument?.querySelector("nav") != null && getComputedStyle(f.contentDocument.querySelector("nav")).display === "flex")',
      ),
    )
    .toBe(true)
  return { ...launched, panel }
}

test('a lead lays out boards; the person sees every board, one at a time and every page, and points at a part to say what to change', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page, panel } = await open(home)
  try {
    // Every board of the first page, side by side, fitted; its controls float over them, drawn in the canvas's own page.
    await expect
      .poll(() => inCanvas<boolean>(electronApp, `document.querySelector('.althar-controls [role="toolbar"]') !== null`))
      .toBe(true)
    await expect.poll(() => controlsSay(electronApp)).toMatch(/Directions[\s\S]*\d+%/)
    // None of them is the window's: the panel has no bar of its own.
    await expect(panel.getByRole('toolbar', { name: 'Tools' })).toHaveCount(0)
    // The ground runs in a world of its own: the canvas's page never sees it.
    expect(await inCanvas<string>(electronApp, 'typeof window.__altharGround')).toBe('undefined')
    await shoot(page, electronApp, page, 'test-results/boards-every.png')

    // One board at a time, stepped through.
    await pressControl(electronApp, '^One board at a time')
    await expect.poll(() => controlsSay(electronApp)).toContain('1 of 7')
    await expect.poll(() => frames(electronApp)).toBe(1)
    await pressControl(electronApp, '^Next board')
    await expect.poll(() => controlsSay(electronApp)).toContain('2 of 7')
    await expect.poll(() => controlsSay(electronApp)).toContain('The card leads')
    // The keys still step it, from the canvas.
    await expect.poll(() => inCanvas<boolean>(electronApp, `document.activeElement === document.body`)).toBe(true)
    await expect.poll(() => canvasView(electronApp)).not.toBeNull()
    await expect
      .poll(() => inCanvas<boolean>(electronApp, `document.querySelector('iframe')?.contentDocument?.querySelector('nav') != null`))
      .toBe(true)
    await shoot(page, electronApp, panel, 'test-results/boards-one.png')

    // Every page at once, a row each, from the pages menu, which opens over the boards.
    await pressControl(electronApp, '^Every board$')
    await pressControl(electronApp, '^Pages: ')
    await expect.poll(() => controlAt(electronApp, 'Every page')).not.toBeNull()
    await shoot(page, electronApp, panel, 'test-results/boards-pages-menu.png')
    await pressControl(electronApp, '^Every page')
    await expect.poll(() => frames(electronApp)).toBe(6)
    await expect.poll(() => canvasView(electronApp)).not.toBeNull()
    await shoot(page, electronApp, panel, 'test-results/boards-every-page.png')

    // Back to the directions, the person points at the button on the first board and says what to change.
    await pressControl(electronApp, '^Pages: ')
    await pressControl(electronApp, '^Directions')
    await expect.poll(() => frames(electronApp)).toBe(4)
    // Its boards are counted as they're laid out, before their pages have loaded.
    await expect
      .poll(() =>
        inCanvas<boolean>(electronApp, `document.querySelector('iframe')?.contentDocument?.querySelector('[data-part="go"]') != null`),
      )
      .toBe(true)
    await pressIn(electronApp, await partOf(electronApp, 'go'))
    const field = page.getByRole('textbox', { name: 'Comment on button.go' })
    await expect(field).toBeVisible()
    await field.fill('Say what happens: Send Ana her class.')
    await shoot(page, electronApp, panel, 'test-results/boards-point.png')
    await field.press('Enter')
    await expect(page.getByRole('button', { name: /Say what happens/ })).toBeVisible()
    // Its pin is on the part, drawn as a draft.
    await expect.poll(async () => (await canvasView(electronApp)) !== null).toBe(true)
    await shoot(page, electronApp, page, 'test-results/boards-pinned.png')

    // Beside the task, the canvas is what it is, floating on it beside its zoom: its name, which opens the artifact itself,
    // where it is saved and downloaded, and its close. Nothing of it is in the task's header, and it has no head of its own.
    await expect(panel.getByRole('button', { name: 'Close the panel' })).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Save to repo' })).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Download' })).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Open Gift a class', exact: true })).toHaveCount(0)
    await expect.poll(() => controlsSay(electronApp)).toContain('Gift a class')
    await pressControl(electronApp, '^Open Gift a class')

    // It opens as itself, with its own chat: one row over it all, the artifact's, and the canvas with no head of its own.
    await expect(page.getByRole('button', { name: 'Back to Artifacts' })).toBeVisible()
    await expect(page.getByRole('button', { name: /^Gift a class/ })).toBeVisible()
    await expect(page.getByText('Lead of Gift a class')).toBeVisible()
    await expect(page.getByRole('radiogroup', { name: 'View' })).toHaveCount(0)
    await expect(page.getByRole('region', { name: 'Its chat' })).toBeVisible()
    await expect.poll(async () => (await canvasView(electronApp))?.address).toMatch(/\/v1\/\.althar\/boards\.html$/)
    await expect.poll(() => frames(electronApp)).toBe(4)
    await expect.poll(() => controlsSay(electronApp)).toMatch(/Directions/)
    await shoot(page, electronApp, page, 'test-results/boards-from-artifacts.png')

    // Save to repo, in the artifact's row, opens on the project's place for artifacts, the canvas's folder named in place; the
    // canvas steps aside for it.
    await page.getByRole('button', { name: 'Save to repo' }).click()
    const save = page.getByRole('dialog', { name: 'Save to repo' })
    await expect(save.getByRole('textbox', { name: 'Its folder’s name' })).toHaveValue('gift-a-class')
    await expect.poll(() => canvasView(electronApp)).toBeNull()
    await shoot(page, electronApp, page, 'test-results/boards-save.png')
    await page.keyboard.press('Escape')
    await expect(save).toBeHidden()
    // Download offers what a canvas of boards downloads as.
    await page.getByRole('button', { name: 'Download' }).click()
    await expect(page.getByRole('menuitem', { name: /PNG, a board each/ })).toBeVisible()
    await expect(page.getByRole('menuitem', { name: /PDF, a page a board/ })).toBeVisible()
    await expect.poll(() => canvasView(electronApp)).toBeNull()
    await shoot(page, electronApp, page, 'test-results/boards-download.png')
    await page.keyboard.press('Escape')
    await expect.poll(() => canvasView(electronApp)).not.toBeNull()

    // The files themselves, where the person picks (the system's dialogs answered here): a PNG a board, page by page, each at
    // its board's size, pages and pictures alike; and a PDF, a page a board.
    const into = mkdtempSync(join(tmpdir(), 'althar-download-'))
    await electronApp.evaluate(({ dialog }, folder) => {
      dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [folder] })) as never
      dialog.showSaveDialog = (async () => ({ canceled: false, filePath: `${folder}/gift-a-class.pdf` })) as never
    }, into)
    await page.getByRole('button', { name: 'Download' }).click()
    await page.getByRole('menuitem', { name: /PNG, a board each/ }).click()
    await expect.poll(() => pngsIn(into).length).toBe(7)
    const pngs = pngsIn(into)
    expect(pngs.map((one) => one.split('/').slice(-2).join('/'))).toEqual([
      'Directions/A present first.png',
      'Directions/Phone.png',
      'Directions/Pick the class.png',
      'Directions/The card leads.png',
      'Receipt/Desktop.png',
      'Receipt/Email.png',
      'Receipt/Stamp.png',
    ])
    const sizes = Object.fromEntries(pngs.map((one) => [one.split('/').slice(-2).join('/'), sizeOf(one)]))
    expect(sizes['Directions/A present first.png']).toEqual({ width: 1440, height: 900 })
    expect(sizes['Directions/Phone.png']).toEqual({ width: 390, height: 844 })
    expect(sizes['Receipt/Email.png']).toEqual({ width: 600, height: 900 })
    expect(sizes['Receipt/Stamp.png']).toEqual({ width: 480, height: 300 })
    await expect.poll(() => canvasView(electronApp)).not.toBeNull()
    await page.getByRole('button', { name: 'Download' }).click()
    await page.getByRole('menuitem', { name: /PDF, a page a board/ }).click()
    const pdf = join(into, 'gift-a-class.pdf')
    await expect.poll(() => existsSync(pdf)).toBe(true)
    expect(pagesOf(readFileSync(pdf))).toBe(7)

    // Back to every artifact: it is a card, with a picture of it as it was drawn.
    await page.getByRole('button', { name: 'Back to Artifacts' }).click()
    const cards = page.getByRole('list', { name: 'The project’s artifacts' })
    const card = cards.getByRole('button', { name: /^Gift a class/ })
    await expect(card).toBeVisible()
    await expect(card.locator('img')).toBeVisible()
    await shoot(page, electronApp, page, 'test-results/boards-artifacts.png')
  } finally {
    await electronApp.close()
  }
})

test('a canvas of boards in dark, and in a narrow window', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'dark' }))
  const { electronApp, page, panel } = await open(home, { width: 1100, height: 760 }, 'system')
  try {
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
    await expect.poll(() => controlsSay(electronApp)).toMatch(/Directions/)
    await shoot(page, electronApp, page, 'test-results/boards-dark.png')
    await pressControl(electronApp, '^One board at a time')
    await expect.poll(() => controlsSay(electronApp)).toContain('1 of 7')
    await expect.poll(() => canvasView(electronApp)).not.toBeNull()
    await expect.poll(() => frames(electronApp)).toBe(1)
    await shoot(page, electronApp, panel, 'test-results/boards-dark-one.png')
  } finally {
    await electronApp.close()
  }
})

type At = { readonly x: number; readonly y: number }

/** Sends the canvas's view the person's mouse and keys, one after another. */
const input = (electronApp: ElectronApplication, events: ReadonlyArray<object>) =>
  electronApp.evaluate(async ({ webContents }, list) => {
    const contents = webContents.getAllWebContents().find((one) => one.getURL().startsWith('althar-canvas://'))
    if (contents === undefined) throw new Error('No canvas view.')
    for (const event of list) {
      contents.sendInputEvent(event as Electron.MouseInputEvent)
      // The canvas has drawn since, as it has between a person's own movements.
      await contents.executeJavaScript('new Promise((done) => requestAnimationFrame(() => done(true)))')
    }
  }, events)

const rounded = (at: At) => ({ x: Math.round(at.x), y: Math.round(at.y) })

/** Where the boards are: how far they are moved, and how near. */
const where = (electronApp: ElectronApplication) =>
  inCanvas<{ readonly x: number; readonly y: number; readonly zoom: number }>(
    electronApp,
    `(() => {
      const [x, y, zoom] = document.querySelector('.althar-world').style.transform.match(/-?[\\d.]+/g).map(Number)
      return { x, y, zoom }
    })()`,
  )

const cursor = (electronApp: ElectronApplication) =>
  inCanvas<string>(electronApp, `getComputedStyle(document.querySelector('.althar-catch')).cursor`)

/**
 * A drag with the middle button, or with the left one and Space held, from a point of the view: the boards follow the
 * pointer, a grabbing hand shows while the button is down, and they stay where they are let go.
 */
const drags = async (electronApp: ElectronApplication, from: At, button: 'middle' | 'left', by = { x: 60, y: -140 }) => {
  const x = Math.round(from.x)
  const y = Math.round(from.y)
  const to = { x: x + by.x, y: y + by.y }
  const held = [`${button}buttondown`]
  const before = await where(electronApp)
  const moved = async () => {
    const now = await where(electronApp)
    return { x: Math.round(now.x - before.x), y: Math.round(now.y - before.y), zoom: now.zoom }
  }
  await input(electronApp, [
    ...(button === 'left' ? [{ type: 'keyDown', keyCode: 'Space' }] : []),
    { type: 'mouseMove', x, y },
    { type: 'mouseDown', x, y, globalX: x, globalY: y, button, clickCount: 1 },
    ...[{ x: x + by.x / 2, y: y + by.y / 2 }, to].map((at) => ({
      type: 'mouseMove',
      ...at,
      globalX: at.x,
      globalY: at.y,
      button,
      modifiers: held,
    })),
  ])
  await expect.poll(moved).toEqual({ ...by, zoom: before.zoom })
  await expect.poll(() => cursor(electronApp)).toBe('grabbing')
  await input(electronApp, [
    { type: 'mouseUp', ...to, globalX: to.x, globalY: to.y, button, clickCount: 1 },
    ...(button === 'left' ? [{ type: 'keyUp', keyCode: 'Space' }] : []),
    // Moved on with nothing held, the boards stay.
    { type: 'mouseMove', x, y },
  ])
  await expect.poll(() => cursor(electronApp)).not.toBe('grabbing')
  expect(await moved()).toEqual({ ...by, zoom: before.zoom })
}

/** What the boards' own pages heard of the pointer since last asked, and the links that opened outside. */
const heard = async (electronApp: ElectronApplication) => ({
  boards: await inCanvas<ReadonlyArray<string>>(electronApp, 'window.__heard.splice(0)'),
  outside: await electronApp.evaluate(() => (globalThis as { __outside?: Array<string> }).__outside?.splice(0) ?? []),
})

test('on tall boards, a drag with the middle button or with Space held moves around from anywhere, and presses nothing', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page } = await open(home, undefined, undefined, {
    tag: 'canvas-tall',
    name: 'gift-screens',
    title: 'Gift screens',
    frames: 2,
  })
  try {
    await electronApp.evaluate(({ shell }) => {
      const opened: Array<string> = []
      Object.assign(globalThis, { __outside: opened })
      shell.openExternal = async (url) => void opened.push(url)
    })
    await expect
      .poll(() => inCanvas<boolean>(electronApp, `document.querySelector('.althar-controls [role="toolbar"]') !== null`))
      .toBe(true)
    // Every board's page listens for the pointer, on its window and its document, as a design's own scripts would.
    await inCanvas(
      electronApp,
      `(window.__heard = [], [...document.querySelectorAll('iframe')].forEach((frame) =>
        ['pointerdown', 'mousedown', 'mouseup', 'click', 'auxclick'].forEach((kind) =>
          [frame.contentWindow, frame.contentDocument].forEach((target) =>
            target.addEventListener(kind, () => window.__heard.push(kind), true)))), true)`,
    )
    // At their own size, a board is taller and wider than the panel shows.
    await inCanvas(electronApp, `document.body.dispatchEvent(new KeyboardEvent('keydown', { key: ')', bubbles: true })), true`)
    await expect.poll(async () => (await where(electronApp)).zoom).toBe(1)
    const link = () => partOf(electronApp, 'terms')
    /* The first board's link, brought to the middle of the view. */
    const centre = await inCanvas<At>(electronApp, '({ x: innerWidth / 2, y: innerHeight / 2 })')
    const start = await link()
    await drags(electronApp, centre, 'middle', { x: Math.round(centre.x - start.x), y: Math.round(centre.y - start.y) })
    await shoot(page, electronApp, page, 'test-results/boards-pan-before.png')

    // Pointing at parts: over a board's link, neither drag takes a part or reaches the board.
    for (const button of ['middle', 'left'] as const) {
      await drags(electronApp, await link(), button)
      expect(await heard(electronApp)).toEqual({ boards: [], outside: [] })
    }
    await expect(page.getByRole('textbox', { name: /^Comment on/ })).toHaveCount(0)
    await shoot(page, electronApp, page, 'test-results/boards-pan-after.png')

    // A comment's pin, on the part it is on, is moved around from too.
    await pressIn(electronApp, await partOf(electronApp, 'terms'))
    const comment = page.getByRole('textbox', { name: /^Comment on/ })
    await comment.fill('Say it in plain words.')
    await comment.press('Enter')
    await expect(page.getByRole('button', { name: /Say it in plain words/ })).toBeVisible()
    await expect.poll(() => canvasView(electronApp)).not.toBeNull()
    /* The pin sits on the part's top right corner. */
    const pin = () =>
      inCanvas<At>(
        electronApp,
        `(() => {
          const frame = document.querySelector('iframe')
          const inner = frame.contentDocument.querySelector('[data-part="terms"]').getBoundingClientRect()
          const outer = frame.getBoundingClientRect()
          const scale = outer.width / frame.offsetWidth
          return { x: outer.left + inner.right * scale, y: outer.top + inner.top * scale }
        })()`,
      )
    for (const button of ['middle', 'left'] as const) await drags(electronApp, await pin(), button, { x: -30, y: 50 })

    // Starting on the floating controls, either drag moves around and presses none of them, let go over the same one too.
    const tool = () => inCanvas<string>(electronApp, `document.querySelector('.althar-catch').dataset.tool`)
    const use = await controlAt(electronApp, '^Use the boards')
    if (use === null) throw new Error('No tools.')
    for (const button of ['middle', 'left'] as const) {
      await drags(electronApp, use, button, { x: 4, y: -4 })
      expect(await tool()).toBe('point')
    }

    // With the keyboard on a control, a Space-drag still moves around and presses neither it nor the one under it;
    // Space alone still presses the one with the keyboard.
    const focusUse = () => inCanvas(electronApp, `document.querySelector('.althar-controls [aria-label^="Use the boards"]').focus(), true`)
    await focusUse()
    await drags(electronApp, use, 'left', { x: 4, y: -4 })
    expect(await tool()).toBe('point')
    await input(electronApp, [
      { type: 'keyDown', keyCode: 'Space' },
      { type: 'char', keyCode: ' ' },
      { type: 'keyUp', keyCode: 'Space' },
    ])
    await expect.poll(tool).toBe('use')
    await pressControl(electronApp, '^Point at a part')
    await expect.poll(tool).toBe('point')

    // From an item of the zoom's menu, which has the keyboard while open, the same: the zoom stays as it was.
    await pressControl(electronApp, '^Zoom: ')
    await expect.poll(() => controlAt(electronApp, '^200%')).not.toBeNull()
    await expect.poll(() => inCanvas<boolean>(electronApp, `document.activeElement.closest('[role="menu"]') !== null`)).toBe(true)
    const twice = await controlAt(electronApp, '^200%')
    if (twice === null) throw new Error('No zoom menu.')
    await drags(electronApp, twice, 'left', { x: 4, y: -4 })
    await input(electronApp, [
      { type: 'keyDown', keyCode: 'Escape' },
      { type: 'keyUp', keyCode: 'Escape' },
    ])
    await expect.poll(() => controlAt(electronApp, '^200%')).toBeNull()
    expect((await where(electronApp)).zoom).toBe(1)

    // Using the boards as pages, the same: the link neither opens nor hears of it.
    await pressControl(electronApp, '^Use the boards')
    await expect.poll(tool).toBe('use')
    for (const button of ['middle', 'left'] as const) {
      await drags(electronApp, await link(), button, { x: -50, y: 90 })
      expect(await heard(electronApp)).toEqual({ boards: [], outside: [] })
    }
    // A middle click that doesn't move opens nothing either.
    await input(electronApp, [
      { type: 'mouseDown', ...rounded(await link()), button: 'middle', clickCount: 1 },
      { type: 'mouseUp', ...rounded(await link()), button: 'middle', clickCount: 1 },
    ])
    expect(await heard(electronApp)).toEqual({ boards: [], outside: [] })

    // With the keyboard in a board, after a press in it, Space still moves around; typed in its field, Space is a space.
    const beside = await link()
    const board = { x: beside.x + 160, y: beside.y }
    await pressIn(electronApp, board)
    await expect.poll(() => inCanvas<string>(electronApp, 'document.activeElement.tagName')).toBe('IFRAME')
    await inCanvas(electronApp, 'window.__heard.length = 0')
    await drags(electronApp, await link(), 'left')
    expect((await heard(electronApp)).boards).toEqual([])
    const field = await partOf(electronApp, 'name')
    await drags(electronApp, await link(), 'middle', { x: Math.round(centre.x - field.x), y: 0 })
    await pressIn(electronApp, await partOf(electronApp, 'name'))
    await input(electronApp, [
      { type: 'keyDown', keyCode: 'Space' },
      { type: 'char', keyCode: ' ' },
      { type: 'keyUp', keyCode: 'Space' },
    ])
    await expect
      .poll(() => inCanvas<string>(electronApp, `document.querySelector('iframe').contentDocument.querySelector('input').value`))
      .toBe(' ')

    // A board that went to a page on the web, which nothing of Althar's reaches into: it is moved around from too, and
    // hears no press of it; a plain click there is still its own.
    const server = createServer((_request, response) => {
      response.setHeader('content-type', 'text/html')
      response.end(
        `<body style="height:100vh;margin:0">Elsewhere<script>for (const kind of ['pointerdown', 'mousedown', 'click', 'auxclick']) addEventListener(kind, () => parent.postMessage(kind, '*'), true); parent.postMessage('loaded', '*')</script>`,
      )
    })
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
    try {
      const { port } = server.address() as { port: number }
      await inCanvas(
        electronApp,
        `(window.__away = [], addEventListener('message', (event) => window.__away.push(event.data)),
          document.querySelector('iframe').src = 'http://127.0.0.1:${port}/', true)`,
      )
      const away = () => inCanvas<ReadonlyArray<string>>(electronApp, 'window.__away.splice(0)')
      await expect.poll(away).toContain('loaded')
      // The pointer of a browser's own tools, which finds the page under it as the person's does.
      const canvas = electronApp.windows().find((one) => one.url().startsWith('althar-canvas://'))
      if (canvas === undefined) throw new Error('No canvas page.')
      const over = () =>
        inCanvas<At>(
          electronApp,
          `(() => {
            const box = document.querySelector('iframe').getBoundingClientRect()
            return { x: Math.round((Math.max(0, box.left) + Math.min(innerWidth, box.right)) / 2),
              y: Math.round((Math.max(0, box.top) + Math.min(innerHeight, box.bottom)) / 2) }
          })()`,
        )
      for (const button of ['middle', 'left'] as const) {
        const at = await over()
        const before = await where(electronApp)
        if (button === 'left') await canvas.keyboard.down(' ')
        await canvas.mouse.move(at.x, at.y)
        await canvas.mouse.down({ button })
        await canvas.mouse.move(at.x + 30, at.y + 20)
        await expect.poll(async () => (await where(electronApp)).x).toBeGreaterThan(before.x)
        await canvas.mouse.up({ button })
        if (button === 'left') await canvas.keyboard.up(' ')
        expect(await away()).toEqual([])
      }
      const at = await over()
      await canvas.mouse.click(at.x, at.y)
      await expect.poll(away).toContain('click')
    } finally {
      server.close()
    }
  } finally {
    await electronApp.close()
  }
})
