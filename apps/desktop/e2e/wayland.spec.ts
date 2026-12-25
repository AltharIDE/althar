import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { type App, appKind, expect, launch } from './driver/driver'
import { copyPicture } from './driver/clipboard'
import { openFirstProject, startTask, toConversation } from './driver/flows'
import { dragByPointer, processOf } from './driver/frame'
import { openBeside } from './driver/hooks'
import { launchWithPage } from './driver/page'
import { onWayland, seat, swayAt, swayMove, swayScale, swayWindow } from './driver/sway'

/*
 * The window on a Wayland desktop, by a keyboard and a pointer of the compositor's own, as a person has them: what they type,
 * copy and paste there, and the window moved, resized and made as large as the screen. Elsewhere the driver's own hand does as
 * well; here the compositor takes a copy, a move or a resize only after a press it made itself.
 */

test.skip(!onWayland(), 'a Wayland session’s own (scripts/onWayland.sh)')

const opened = async (act: (app: App, pid: number) => Promise<void>) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const app = await launch(home)
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await app.window.still()
    await act(app, processOf(app))
  } finally {
    await app.close()
  }
}
const words = (app: App) => app.window.getByRole('textbox', { name: /^Tell .* something/ })
const copy = (said: string | Buffer, ...given: ReadonlyArray<string>) =>
  execFileSync('wl-copy', given, { input: said, stdio: ['pipe', 'ignore', 'ignore'] })

/** Where the window is once it holds still. */
const settled = async (pid: number) => {
  let last = ''
  await expect
    .poll(() => {
      const [now, before] = [JSON.stringify(swayWindow(pid).rect), last]
      last = now
      return now === before
    })
    .toBe(true)
  return swayWindow(pid).rect
}

/** Presses the middle of a part by the pointer itself. */
const press = async (app: App, pid: number, box: ReturnType<typeof words>, button = 'left') => {
  const at = await box.boundingBox()
  if (at === null) throw new Error('Nothing is there to press')
  const { rect } = swayWindow(pid)
  seat(
    ...swayAt(rect.x + at.x + Math.min(at.width / 2, 60), rect.y + at.y + at.height / 2),
    ',',
    'wait',
    50,
    ',',
    'press',
    button,
    ',',
    'release',
    button,
  )
}

test('types, copies and pastes with other programs, by the keyboard itself', async () => {
  await opened(async (app, pid) => {
    const box = words(app)
    await press(app, pid, box)
    seat('type', 'Refunds go twice!')
    await expect(box).toHaveValue('Refunds go twice!')
    seat('key', 'ctrl+a', ',', 'key', 'ctrl+c')
    await expect.poll(() => spawnSync('wl-paste', ['--no-newline'], { encoding: 'utf8' }).stdout).toBe('Refunds go twice!')
    seat('key', 'ctrl+x')
    await expect(box).toHaveValue('')
    copy('Žluťoučký kůň\nfrom another program')
    seat('key', 'ctrl+v')
    await expect(box).toHaveValue('Žluťoučký kůň\nfrom another program')
    // What was copied elsewhere since is what goes in, not what Althar copied last.
    seat('key', 'ctrl+a', ',', 'key', 'ctrl+x')
    copy('and again')
    seat('key', 'ctrl+v')
    await expect(box).toHaveValue('and again')
    // A picture with no file behind it, as a screenshot's.
    const picture = join(tmpdir(), 'althar-wayland.png')
    execFileSync('convert', ['-size', '40x30', 'xc:teal', picture])
    copy(readFileSync(picture), '--type', 'image/png')
    seat('key', 'ctrl+v')
    await expect(app.window.getByRole('list', { name: '1 attachment to send' })).toBeVisible()
    // And one Althar has copied is another program's to paste, as the picture it is.
    if (appKind() === 'native') {
      await copyPicture(app, picture)
      await expect.poll(() => spawnSync('wl-paste', ['--list-types'], { encoding: 'utf8' }).stdout.split('\n')).toContain('image/png')
      expect(spawnSync('wl-paste', ['--type', 'image/png']).stdout.equals(readFileSync(picture))).toBe(true)
    }
  })
})

test('the window is resized by its edges and its corners, and no smaller than it goes', async () => {
  await opened(async (app, pid) => {
    swayMove(pid, 100, 60)
    await expect.poll(() => swayWindow(pid).rect).toEqual({ x: 100, y: 60, width: 1280, height: 840 })
    const { width, height } = swayWindow(pid).rect
    // Its bar goes from one side to the other, but for what it always leaves beside it.
    const drawn = async () => Math.round((await app.window.getByRole('banner').first().boundingBox())?.width ?? 0)
    const beside = width - (await drawn())
    // What the pointer went before the compositor took the window over isn't counted, in Electron's either: about a tenth of it.
    const near = (from: number, to: number) => (at: number) => at >= from && at <= to
    dragByPointer(app, [
      [width - 2, height / 2],
      [width - 102, height / 2],
    ])
    await expect.poll(() => near(1175, 1200)(swayWindow(pid).rect.width)).toBe(true)
    const once = await settled(pid)
    expect(once).toEqual({ ...once, x: 100, y: 60, height: 840 })
    // It is drawn as large as the compositor last said.
    await expect.poll(drawn).toBe(once.width - beside)
    // From the left, its right edge stays where it is, within two of the pointer’s steps: sway 1.9 takes a size the window
    // had on the way for the container's own, beside the place it had already gone to.
    dragByPointer(app, [
      [1, height / 2],
      [81, height / 2],
    ])
    await expect.poll(() => near(160, 185)(swayWindow(pid).rect.x)).toBe(true)
    const twice = await settled(pid)
    expect(Math.abs(twice.x + twice.width - once.x - once.width)).toBeLessThanOrEqual(20)
    await expect.poll(drawn).toBe(twice.width - beside)
    dragByPointer(app, [
      [twice.width - 2, 838],
      [300, 200],
    ])
    await expect.poll(() => swayWindow(pid).rect).toEqual({ x: twice.x, y: 60, width: 880, height: 600 })
  })
})

test('the window is moved by its bar', async () => {
  await opened(async (app, pid) => {
    const { window: page } = app
    swayMove(pid, 100, 60)
    await expect.poll(() => swayWindow(pid).rect.x).toBe(100)
    const last = await page.getByRole('button', { name: 'New project' }).first().boundingBox()
    if (last === null) throw new Error('No bar')
    // From a whole pixel: the window is taken at the drag's first step, an eighth of the way, so how far it goes is then the
    // same wherever the bar's words put its buttons.
    const [x, y] = [Math.round(last.x + 200), Math.round(last.y + last.height / 2)]
    dragByPointer(app, [
      [x, y],
      [x + 90, y + 40],
    ])
    await expect.poll(() => swayWindow(pid).rect).toEqual({ x: 179, y: 95, width: 1280, height: 840 })
    // The bar hears the pointer again after it.
    await press(app, pid, words(app))
    seat('type', 'moved')
    await expect(words(app)).toHaveValue('moved')
  })
})

test('an input method composes in the composer, and what is chosen goes in its place', async () => {
  await opened(async (app, pid) => {
    const box = words(app)
    await press(app, pid, box)
    seat('type', 'say ')
    await expect(box).toHaveValue('say ')
    await expect.poll(() => seat('field')).toMatch(/^in/)
    seat('compose', 'nihao', 5)
    await expect(box).toHaveValue('say nihao')
    await app.window.screenshot({ path: 'test-results/wayland-composing.png' })
    seat('compose', 'ni', 2)
    await expect(box).toHaveValue('say ni')
    seat('commit', '你好')
    await expect(box).toHaveValue('say 你好')
    // Let go of with nothing chosen, nothing is left of it; and the keyboard goes on after.
    seat('compose', 'ma', 2)
    seat('compose', '', 0)
    await expect(box).toHaveValue('say 你好')
    seat('type', '!')
    await expect(box).toHaveValue('say 你好!')
  })
})

test('a page beside a conversation copies and pastes with other programs, and is as sharp as its screen', async () => {
  test.skip(appKind() === 'electron', 'its pages are Chromium’s own')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  const body = '<!doctype html><title>Refunds</title><textarea id=words style="width:300px;height:100px">of the page</textarea>'
  const server = createServer((_, answer) => answer.setHeader('content-type', 'text/html').end(body)).listen(0, '127.0.0.1')
  await new Promise((done) => server.once('listening', done))
  const { app, inside } = await launchWithPage(home)
  const { window: page } = app
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await startTask(page, 'Fix the refunds page')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await openBeside(app, `http://127.0.0.1:${(server.address() as AddressInfo).port}/`)
    await expect.poll(() => inside.run<string>('document.title')).toBe('Refunds')
    await page.still()
    const pid = processOf(app)
    expect(await inside.run<number>('devicePixelRatio')).toBeCloseTo(swayScale(pid), 2)

    const at = await inside.drawn()
    if (at === null) throw new Error('No page')
    const { rect } = swayWindow(pid)
    seat(...swayAt(rect.x + at.x + 150, rect.y + at.y + 60), ',', 'wait', 50, ',', 'press', ',', 'release')
    await expect.poll(() => inside.run<string>('document.activeElement.id')).toBe('words')
    seat('key', 'ctrl+a', ',', 'key', 'ctrl+c')
    await expect.poll(() => spawnSync('wl-paste', ['--no-newline'], { encoding: 'utf8' }).stdout).toBe('of the page')
    copy('from another program')
    // Typed on at once: it goes after what is pasted.
    seat('key', 'ctrl+a', ',', 'key', 'ctrl+v', ',', 'type', '!')
    await expect.poll(() => inside.run<string>('words.value')).toBe('from another program!')
    // What is selected in the page is another program's to paste with the middle button, and the page's what is selected there.
    const primary = () => spawnSync('wl-paste', ['--primary', '--no-newline'], { encoding: 'utf8' }).stdout
    seat('key', 'ctrl+a')
    await expect.poll(primary).toBe('from another program!')
    copy('chosen elsewhere', '--primary')
    seat('key', 'end', ',', 'press', 'middle', ',', 'release', 'middle')
    await expect.poll(() => inside.run<string>('words.value')).toContain('chosen elsewhere')
    // It was never the clipboard's.
    seat('key', 'ctrl+a', ',', 'key', 'ctrl+v')
    await expect.poll(() => inside.run<string>('words.value')).toBe('from another program')
    // An input method composes in the page too, and what is chosen goes in its place.
    seat('key', 'end', ',', 'compose', 'nihao', 5)
    await expect.poll(() => inside.run<string>('words.value')).toBe('from another programnihao')
    seat('commit', '你好')
    await expect.poll(() => inside.run<string>('words.value')).toBe('from another program你好')
    // A password is no one's to paste.
    await inside.run(`words.insertAdjacentHTML('afterend', '<input id=secret type=password value=hunter2>'); secret.focus()`)
    seat('key', 'ctrl+a', ',', 'wait', 300)
    expect(await inside.run<string>('getSelection().toString().length + document.activeElement.id')).toMatch(/secret$/)
    expect(primary()).toBe('from another program!chosen elsewhere')
    // A button of the page's copies too, and Althar's own field pastes it.
    await inside.run(`document.body.insertAdjacentHTML('beforeend', '<button id=copy style="position:fixed;left:0;top:150px;width:300px;height:60px">Copy</button>');
      copy.onclick = () => navigator.clipboard.writeText('by its button')`)
    seat(...swayAt(rect.x + at.x + 150, rect.y + at.y + 180), ',', 'wait', 50, ',', 'press', ',', 'release')
    await expect.poll(() => spawnSync('wl-paste', ['--no-newline'], { encoding: 'utf8' }).stdout).toBe('by its button')
  } finally {
    await app.close()
    server.close()
  }
})
