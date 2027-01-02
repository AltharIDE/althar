import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import type { App, Loc } from './driver/app'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { launchWithPage } from './driver/page'
import { zoomOf, zoomTo } from './driver/zoom'

/*
 * Althar zoomed: a page's px are larger, so its window is as many fewer of them, and everything asks that window: which
 * layout has room, where a menu ends, how tall a dialog is, and where the pointer is.
 */

/** What the project runs: a page of its own, at a port of the system's choosing. */
const SERVER = `require('node:http')
  .createServer((_, answer) => answer.setHeader('content-type', 'text/html').end('<title>Zoomed</title><p>As it is anywhere'))
  .listen(0, 'localhost', function () { console.log('http://localhost:' + this.address().port) })`

const WINDOW = { width: 1280, height: 900 }

const started = async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  await app.window.setSize(WINDOW.width, WINDOW.height)
  await openFirstProject(app, repository(home))
  await app.window.emulate({ reducedMotion: 'reduce' })
  return app
}

/** What of `opened` is out of the window at `zoom`, in px: nothing, where all of it shows. */
const outOf = async (opened: Loc, zoom: number) => {
  const box = await opened.boundingBox()
  if (box === null) throw new Error('It isn’t drawn.')
  const [right, bottom] = [WINDOW.width / zoom, WINDOW.height / zoom]
  return Math.max(0, -box.x, -box.y, box.x + box.width - right, box.y + box.height - bottom)
}

const settingsOf = async (app: App) => {
  const page = app.window
  await page.getByRole('button', { name: /^Althar settings/ }).click()
  await page.getByRole('button', { name: /^All settings/ }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  return page.getByRole('navigation', { name: 'Settings', exact: true })
}

for (const level of [-1, 1, 2, 3.5])
  test(`at ${Math.round(zoomOf(level) * 100)}% every menu, popover and dialog opens inside the window, and is pressed where it is`, async () => {
    const app = await started()
    const page = app.window
    const zoom = zoomOf(level)
    try {
      await zoomTo(app, level)
      const button = (name: string | RegExp) => page.getByRole('button', { name, exact: true }).first()
      for (const [opener, opened] of [
        ['More', page.getByRole('menu')],
        ['Run', page.getByRole('menu')],
        ['Choose the microphone', page.getByRole('menu')],
        [/^Althar settings/, page.getByRole('dialog')],
        ['Computers', page.getByRole('menu')],
      ] as const) {
        await button(opener).click()
        await expect(opened).toBeVisible()
        await page.still()
        expect(await outOf(opened, zoom)).toBeLessThan(1)
        await page.keyboard.press('Escape')
        await expect(opened).toHaveCount(0)
      }
      await page.keyboard.press('ControlOrMeta+k')
      const finder = page.getByRole('dialog', { name: 'Search' })
      await expect(finder).toBeVisible()
      await page.still()
      expect(await outOf(finder, zoom)).toBeLessThan(1)
      await page.keyboard.press('Escape')

      // By the pointer, from a menu at the bar's end to the dialog it opens, whose top shows though its button has the focus.
      await button('Computers').click()
      await page.getByRole('menuitem', { name: 'Connect a workspace…', exact: true }).click()
      const dialog = page.getByRole('dialog', { name: 'Your first workspace' })
      await expect(dialog).toBeVisible()
      await page.still()
      expect(await outOf(dialog, zoom)).toBeLessThan(1)
      expect(await outOf(dialog.getByRole('heading', { name: 'Your first workspace' }), zoom)).toBeLessThan(1)
      await expect(dialog.getByRole('button', { name: 'Not now' })).toBeFocused()
    } finally {
      await app.close()
    }
  })

test('zoomed in, a screen takes the layout it has in a window as small', async () => {
  const app = await started()
  const page = app.window
  try {
    const up = page.getByRole('button', { name: /^(Expand )?Up next/ })
    // Three of the board's columns stand open beside the conversation; zoomed, the first folds.
    await expect(page.getByRole('button', { name: 'Collapse Up next' })).toBeVisible()
    await zoomTo(app, 2)
    await expect(page.getByRole('button', { name: 'Collapse Up next' })).toHaveCount(0)
    await expect(up.first()).toBeVisible()

    // The settings' side stands over the page, and goes up with it as it scrolls.
    await zoomTo(app, 0)
    const nav = await settingsOf(app)
    await nav.getByRole('button', { name: 'Tasks', exact: true }).click()
    const title = page.getByRole('heading', { name: 'Tasks', level: 1 })
    const last = nav.getByRole('button', { name: /^About Althar/ })
    await expect(title).toBeVisible()
    const [beside, side] = [await title.boundingBox(), await last.boundingBox()]
    expect(beside!.x).toBeGreaterThan(side!.x + side!.width)
    await zoomTo(app, 4)
    const apart = async () => (await title.boundingBox())!.y - (await last.boundingBox())!.y
    const before = await apart()
    expect(before).toBeGreaterThan(0)
    const top = (await title.boundingBox())!.y
    await page.mouse.move(WINDOW.width / 4, WINDOW.height / 4)
    await page.mouse.wheel(0, 300)
    await expect.poll(async () => top - (await title.boundingBox())!.y).toBeGreaterThan(100)
    await expect.poll(async () => Math.round((await apart()) - before)).toBe(0)
  } finally {
    await app.close()
  }
})

test('a page beside the conversation isn’t zoomed with Althar: it has as many more px, on its own place', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.cjs' } }))
  writeFileSync(join(repo, 'serve.cjs'), SERVER)
  execFileSync('git', ['add', '.'], { cwd: repo })
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', 'commit', '-q', '-m', 'Serve'], { cwd: repo })
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Run npm run dev' }).click()
    await page.keyboard.press('Escape')
    await page
      .getByRole('button', { name: /^Open localhost:\d+$/ })
      .last()
      .click()
    const panel = page.getByRole('complementary', { name: 'Page' })
    await expect.poll(() => inside.run<string>('document.title')).toBe('Zoomed')
    const wide = async () => Math.round((await panel.boundingBox())!.width)
    for (const level of [0, 1]) {
      await zoomTo(app, level)
      // The panel's edge is a px of its own.
      await expect.poll(async () => Math.abs((await inside.run<number>('innerWidth')) - (await wide()) * zoomOf(level))).toBeLessThan(4)
      expect(await inside.run<number>('devicePixelRatio')).toBe(1)
    }
  } finally {
    await app.close()
  }
})
