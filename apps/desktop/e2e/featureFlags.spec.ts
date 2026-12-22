import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { fakeCloud } from './fakeCloud'
import { withFeatures } from './support'

/*
 * The person's Althar account behind its feature flag, in the built app (main/preferences/featureFlags.ts), against
 * Althar Cloud faked on this computer: off, as a release has it, a first run starts at the welcome's tour, Settings has
 * no account, Computers and Pair a phone offer no relay, and nothing reaches the cloud; the Feature flags menu, by its shortcut, turns it on at once, kept across a
 * restart, and off again. Each shot is kept in test-results/featureFlags.
 */

const SHOTS = 'test-results/featureFlags'

const shoot = async (page: Win, name: string) => {
  await page.still()
  await page.screenshot({ path: join(SHOTS, `${name}.png`), animations: 'disabled' })
}

test('keeps accounts off until the Feature flags menu turns them on, with nothing reaching Althar Cloud while off', async () => {
  mkdirSync(SHOTS, { recursive: true })
  const cloud = await fakeCloud()
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const env = { ALTHAR_CLOUD_ORIGIN: cloud.origin }
  let app = await launch(home, env)
  let page = app.window
  // Found in whichever window the app has now: it is launched again below.
  const card = () => page.getByRole('button', { name: /^Sign in to Althar/ })
  const menu = () => page.getByRole('dialog', { name: 'Feature flags' })
  const accounts = () => menu().getByRole('switch', { name: 'Accounts' })
  const settings = async () => {
    // A window just loaded, or loaded again, may not hear the shortcut yet: it's pressed until Settings shows. It only ever
    // goes to Settings, so pressing it again changes nothing.
    const nav = page.getByRole('navigation', { name: 'Settings' })
    await expect(async () => {
      await page.keyboard.press('ControlOrMeta+Shift+Comma')
      expect(await nav.isVisible()).toBe(true)
    }).toPass()
    await nav.getByRole('button', { name: 'Agents' }).click()
    await expect(page.getByRole('heading', { name: 'Agents', level: 1 })).toBeVisible()
  }
  try {
    await page.setSize(1180, 800)
    // Off: a first run starts at the tour, with no door before it.
    await expect(page.getByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Welcome to Althar' })).toHaveCount(0)
    await shoot(page, 'flags-01-first-run-off')
    await openFirstProject(app, repo)
    // Settings opens as before accounts: no card on top of the side, and the account's address opens Agents.
    await settings()
    await expect(card()).toHaveCount(0)
    await shoot(page, 'flags-02-settings-off')
    // Computers has no relay band, and Pair a phone no line offering it: phones reach this computer on its Wi-Fi, as before.
    const main = page.getByRole('main')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
    await expect(main.getByRole('region', { name: 'Phones' })).toBeVisible()
    await expect(page.getByText(/from anywhere/i)).toHaveCount(0)
    await shoot(page, 'flags-02-computers-off')
    await main
      .getByRole('region', { name: 'Phones' })
      .getByRole('button', { name: /^Pair a phone/ })
      .click()
    const pair = page.getByRole('dialog', { name: /^Pair a phone with / })
    await expect(pair).toBeVisible()
    await expect(pair.getByText(/relay|from anywhere|away from its Wi-Fi/i)).toHaveCount(0)
    await expect(pair.getByRole('button', { name: 'Sign in', exact: true })).toHaveCount(0)
    await shoot(page, 'flags-02-pair-a-phone-off')
    await page.keyboard.press('Escape')
    await expect(pair).toBeHidden()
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
    // The window opened with it off; loaded again, it reads it as it is now.
    await page.reload()
    await settings()
    await expect(card()).toBeVisible()

    // Kept across a restart; and on, signing in reaches the cloud as it does now.
    await app.close()
    app = await launch(home, env)
    page = app.window
    await page.setSize(1180, 800)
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
    await app.close()
    await cloud.close()
  }
})

test('ignores Accounts a profile kept on, as a packaged app: no door, no account, no menu, nothing reaching Althar Cloud', async () => {
  mkdirSync(SHOTS, { recursive: true })
  const cloud = await fakeCloud()
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  // A profile a build from source turned Accounts on in, opened by a release (main/main.ts, ALTHAR_AS_PACKAGED).
  withFeatures(home, { accounts: true })
  const app = await launch(home, { ALTHAR_CLOUD_ORIGIN: cloud.origin, ALTHAR_AS_PACKAGED: '1' })
  const page = app.window
  try {
    await page.setSize(1180, 800)
    await expect(page.getByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Welcome to Althar' })).toHaveCount(0)
    // The window is handed every flag off, and no way to change one.
    expect(await app.features()).toEqual({ accounts: false, changes: false })
    await openFirstProject(app, repo)
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await expect(page.getByRole('heading', { name: 'Agents', level: 1 })).toBeVisible()
    await expect(page.getByRole('button', { name: /^Sign in to Althar/ })).toHaveCount(0)
    // Its shortcut opens nothing.
    await page.keyboard.press('ControlOrMeta+Alt+Shift+KeyF')
    await expect(page.getByRole('heading', { name: 'Agents', level: 1 })).toBeVisible()
    await expect(page.getByRole('dialog', { name: 'Feature flags' })).toHaveCount(0)
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Computers' }).click()
    await expect(page.getByRole('main').getByRole('region', { name: 'Phones' })).toBeVisible()
    await expect(page.getByText(/from anywhere/i)).toHaveCount(0)
    await shoot(page, 'flags-07-packaged-computers')
    expect(cloud.heard()).toEqual([])
  } finally {
    await app.close()
    await cloud.close()
  }
})
