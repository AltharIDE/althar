import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { fakeCloud } from './fakeCloud'
import { launch, openFirstProject, sizeWindow, still } from './support'

/*
 * The person's Althar account behind its feature flag, in the built app (main/preferences/featureFlags.ts), against
 * Althar Cloud faked on this computer: off, as a release has it, a first run starts at the welcome's tour, Settings has
 * no account, and nothing reaches the cloud; the Feature flags menu, by its shortcut, turns it on at once, kept across a
 * restart, and off again. Each shot is kept in test-results/featureFlags.
 */

const SHOTS = 'test-results/featureFlags'

const shoot = async (page: Page, name: string) => {
  await still(page)
  await page.screenshot({ path: join(SHOTS, `${name}.png`), scale: 'css', animations: 'disabled' })
}

test('keeps accounts off until the Feature flags menu turns them on, with nothing reaching Althar Cloud while off', async () => {
  mkdirSync(SHOTS, { recursive: true })
  const cloud = await fakeCloud()
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const env = { ALTHAR_CLOUD_ORIGIN: cloud.origin }
  let { electronApp, page } = await launch(home, env)
  // Found in whichever window the app has now: it is launched again below.
  const card = () => page.getByRole('button', { name: /^Sign in to Althar/ })
  const menu = () => page.getByRole('dialog', { name: 'Feature flags' })
  const accounts = () => menu().getByRole('switch', { name: 'Accounts' })
  const settings = async () => {
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await expect(page.getByRole('heading', { name: 'Agents', level: 1 })).toBeVisible()
  }
  try {
    await sizeWindow(electronApp, page, 1180, 800)
    // Off: a first run starts at the tour, with no door before it.
    await expect(page.getByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Welcome to Althar' })).toHaveCount(0)
    await shoot(page, 'flags-01-first-run-off')
    await openFirstProject(electronApp, page, repo)
    // Settings opens as before accounts: no card on top of the side, and the account's address opens Agents.
    await settings()
    await expect(card()).toHaveCount(0)
    await shoot(page, 'flags-02-settings-off')
    expect(cloud.heard()).toEqual([])

    // The menu, by ⌘⌥⇧F: Accounts on, at once, in Settings behind it.
    await page.keyboard.press('ControlOrMeta+Alt+Shift+KeyF')
    await expect(accounts()).toHaveAttribute('aria-checked', 'false')
    await shoot(page, 'flags-03-menu-off')
    await accounts().click()
    await expect(accounts()).toHaveAttribute('aria-checked', 'true')
    await shoot(page, 'flags-04-menu-on')
    await page.keyboard.press('Escape')
    await expect(menu()).toBeHidden()
    await expect(card()).toBeVisible()

    // Kept across a restart; and on, signing in reaches the cloud as it does now.
    await electronApp.close()
    ;({ electronApp, page } = await launch(home, env))
    await sizeWindow(electronApp, page, 1180, 800)
    await settings()
    await card().click()
    await expect(page.getByRole('heading', { name: 'Your account', level: 1 })).toBeVisible()
    await shoot(page, 'flags-05-settings-on')
    await page.getByRole('main').getByRole('button', { name: 'Sign in', exact: true }).click()
    await expect(page.getByRole('main').getByText('Waiting for your browser')).toBeVisible()
    await expect.poll(() => cloud.heard()).toContain('POST /api/device/code')

    // Off again: the account goes from Settings at once, and its page gives way to Agents (the runtime stops the sign-in
    // under way, as tests/connections/cloudAccount.test.ts shows).
    await page.keyboard.press('ControlOrMeta+Alt+Shift+KeyF')
    await accounts().click()
    await expect(accounts()).toHaveAttribute('aria-checked', 'false')
    await page.keyboard.press('Escape')
    await expect(page.getByRole('heading', { name: 'Agents', level: 1 })).toBeVisible()
    await expect(card()).toHaveCount(0)
    await shoot(page, 'flags-06-off-again')
  } finally {
    await electronApp.close()
    await cloud.close()
  }
})
