import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { chromeTheme, pageColour, paper, systemDark } from './driver/internals'

/*
 * Light or dark, as Settings › Appearance says. Kept dark, the window opens
 * dark: its paper (what shows before the page draws, and round it as it
 * resizes) is the page's dark shade, and the page is dark from its first
 * frame, so it never flashes white. Changed in Settings, both follow at once.
 */

test('opens dark when kept dark, and follows Settings › Appearance at once', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'dark' }))
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    // The page took the scheme before it drew, and the window's paper under it is the page's dark.
    await expect.poll(() => page.appearance()).toBe('dark')
    expect(await paper(app)).toContain('#1C1A17')
    expect(await chromeTheme(app)).toBe('dark')
    expect(await pageColour(app)).toBe('rgb(28, 26, 23)')
    await page.screenshot({ path: 'test-results/appearance-dark-first-screen.png', animations: 'disabled' })

    await openFirstProject(app, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Appearance' }).click()
    const choice = page.getByRole('main').getByRole('radiogroup', { name: 'Light or dark' })
    await expect(choice.getByRole('radio', { name: 'Dark' })).toHaveAttribute('aria-checked', 'true')
    await page.screenshot({ path: 'test-results/appearance-dark-settings.png', animations: 'disabled' })

    // Light, at once: the page and the window's paper.
    await choice.getByRole('radio', { name: 'Light' }).click()
    await expect.poll(() => page.appearance()).toBe('light')
    await expect.poll(() => paper(app)).toContain('#F4F2EC')
    await page.screenshot({ path: 'test-results/appearance-light-settings.png', animations: 'disabled' })

    // As the system is: whatever the system says now, the page and the paper agree with it.
    await choice.getByRole('radio', { name: /^Match/ }).click()
    const dark = await systemDark(app)
    await expect.poll(() => page.appearance()).toBe(dark ? 'dark' : 'light')
    await expect.poll(() => paper(app)).toContain(dark ? '#1C1A17' : '#F4F2EC')
  } finally {
    await app.close()
  }
})
