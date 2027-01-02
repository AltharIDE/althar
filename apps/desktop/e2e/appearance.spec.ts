import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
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

test('is drawn larger in the same window as the desktop’s text grows while it is open, and as it was after', async () => {
  test.skip(
    process.platform !== 'linux' || appKind() !== 'native' || (process.env.DISPLAY ?? '') === '',
    'X11’s own, which Chromium hears by GTK’s settings',
  )
  const app = await launch(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  const kept = execFileSync('xprop', ['-root', '-notype', '-f', 'RESOURCE_MANAGER', '8s', ' $0', 'RESOURCE_MANAGER'], { encoding: 'utf8' })
  const says = (dpi: number) =>
    execFileSync('xprop', ['-root', '-f', 'RESOURCE_MANAGER', '8s', '-set', 'RESOURCE_MANAGER', `Xft.dpi:\t${dpi}\n`])
  // The window's right edge, by the button that is always as far from it: 1280 pixels wide, it has room for 853.
  const edge = async () => {
    const close = await app.window.getByRole('button', { name: 'Close the window' }).boundingBox()
    return Math.round((close?.x ?? 0) + (close?.width ?? 0))
  }
  try {
    // The welcome takes the place of what the window opens with, whose bar is another.
    await expect(app.window.getByRole('heading', { name: 'Work happens in projects' })).toBeVisible()
    await app.window.still()
    const before = await edge()
    expect(before).toBeGreaterThan(1200)
    says(144)
    await expect.poll(edge).toBe(before - 427)
    says(96)
    await expect.poll(edge).toBe(before)
  } finally {
    // The display is the next spec's too, which starts by what it says.
    if (!kept.includes('Xft.dpi')) execFileSync('xprop', ['-root', '-remove', 'RESOURCE_MANAGER'])
    await app.close()
  }
})
