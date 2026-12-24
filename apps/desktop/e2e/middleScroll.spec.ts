import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, say } from './driver/flows'
import { middleButton } from './driver/otherApps'

/*
 * The middle button pressed over what scrolls, as Windows has it: the content goes the way the pointer is from there, until the
 * next press, or until the button is let go further off. Another system's native app is asked to, so all it stands on is held there.
 */

test('the middle button scrolls the conversation the way the pointer goes, and the next press ends it', async () => {
  test.skip(appKind() === 'electron' && process.platform !== 'win32', 'Chromium has it on Windows alone')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1100, 640)
    await openFirstProject(app, repository(projects))
    for (const n of [1, 2]) await say(page, `Question ${n}: what does the checkout retry do?`)
    await expect(page.getByText(/^read_turn says whether/).first()).toBeVisible()
    await page.still()
    await page.scrollTo(0)
    await expect.poll(() => page.scrolled()).toBeLessThan(2)
    const middle = await middleButton(app)
    const [x, y] = [250, 300]

    // Let go where it was pressed, it follows the pointer.
    await middle.press(x, y)
    await middle.letGo(x, y)
    await middle.move(x, y + 60)
    await expect.poll(() => page.scrolled()).toBeGreaterThan(40)
    // The next press ends it, and it stays there.
    await page.mouse.click(x, y + 60)
    const stands = await page.scrolled()
    await page.still()
    expect(Math.abs((await page.scrolled()) - stands)).toBeLessThan(2)

    // Dragged up it goes back, and ends as the button is let go.
    await middle.press(x, y)
    await middle.move(x, y - 80)
    await expect.poll(() => page.scrolled()).toBeLessThan(stands)
    await middle.letGo(x, y - 80)
    const back = await page.scrolled()
    await page.still()
    expect(Math.abs((await page.scrolled()) - back)).toBeLessThan(2)
  } finally {
    await app.close()
  }
})
