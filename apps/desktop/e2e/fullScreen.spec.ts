import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { fillScreen, fillsScreen, tellFullScreen } from './driver/fullScreen'

/*
 * In full screen macOS draws no traffic lights, so the bar keeps no room for them: the tabs move into it, and back once the
 * window leaves full screen. A spec's window is kept clear of the person's screen, so it is told it went, as the system tells it
 * (driver/fullScreen.ts). Elsewhere the bar keeps no room
 * for lights at all, so only a Mac's moves.
 */

test('moves the tabs into the traffic lights’ room in full screen, and back out of it', async () => {
  test.skip(process.platform !== 'darwin', 'only a Mac keeps room for the system’s traffic lights')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await expect(tabs).toBeVisible()
    const left = async () => (await tabs.boundingBox())?.x ?? Number.NaN
    const windowed = await left()
    const bar = { x: 0, y: 0, width: 640, height: 44 }

    await page.still()
    await page.screenshot({ path: 'test-results/full-screen-before.png', clip: bar })
    await tellFullScreen(app, true)
    await expect.poll(left).toBeLessThan(windowed - 40)
    await page.still()
    await page.screenshot({ path: 'test-results/full-screen-in.png', clip: bar })

    await tellFullScreen(app, false)
    await expect.poll(left).toBe(windowed)
    await page.still()
    await page.screenshot({ path: 'test-results/full-screen-out.png', clip: bar })
  } finally {
    await app.close()
  }
})

test('fills the screen as the menu asks, its tabs in the traffic lights’ room, and comes back as it was', async () => {
  test.skip(process.platform !== 'darwin', 'only a Mac keeps room for the system’s traffic lights')
  // It takes the person's whole screen, so only where the specs run in the foreground, as on a runner no one is at.
  test.skip(process.env.ALTHAR_E2E_FOREGROUND !== '1', 'fills the screen of whoever runs it: set ALTHAR_E2E_FOREGROUND=1')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    const tabs = page.getByRole('navigation', { name: 'Projects' })
    await expect(tabs).toBeVisible()
    const left = async () => (await tabs.boundingBox())?.x ?? Number.NaN
    const windowed = await left()

    await fillScreen(app, true)
    await expect.poll(() => fillsScreen(app)).toBe(true)
    await expect.poll(left).toBeLessThan(windowed - 40)
    await page.still()
    await page.screenshot({ path: 'test-results/full-screen-filled.png' })

    await fillScreen(app, false)
    await expect.poll(() => fillsScreen(app)).toBe(false)
    await expect.poll(left).toBe(windowed)
  } finally {
    await app.close()
  }
})
