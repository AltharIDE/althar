import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, still } from './support'

/*
 * In full screen macOS draws no traffic lights, so the bar keeps no room for them: the tabs move into it, and back once the
 * window leaves full screen. The window is told as main hears it go (`althar:full-screen`); a spec's window is kept clear of
 * the person's screen, so it is told by the window's own events, as the system sends them. Elsewhere the bar keeps no room
 * for lights at all, so only a Mac's moves.
 */

test('moves the tabs into the traffic lights’ room in full screen, and back out of it', async () => {
  test.skip(process.platform !== 'darwin', 'only a Mac keeps room for the system’s traffic lights')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(home))
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await expect(tabs).toBeVisible()
    const left = async () => (await tabs.boundingBox())?.x ?? Number.NaN
    const windowed = await left()
    const made = await electronApp.browserWindow(page)
    const bar = { x: 0, y: 0, width: 640, height: 44 }

    await still(page)
    await page.screenshot({ path: 'test-results/full-screen-before.png', clip: bar, scale: 'css' })
    await made.evaluate((one) => one.emit('enter-full-screen'))
    await expect.poll(left).toBeLessThan(windowed - 40)
    await still(page)
    await page.screenshot({ path: 'test-results/full-screen-in.png', clip: bar, scale: 'css' })

    await made.evaluate((one) => one.emit('leave-full-screen'))
    await expect.poll(left).toBe(windowed)
    await still(page)
    await page.screenshot({ path: 'test-results/full-screen-out.png', clip: bar, scale: 'css' })
  } finally {
    await electronApp.close()
  }
})
