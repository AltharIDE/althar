import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, still } from './support'

/*
 * A second language, chosen as a person would: Settings › Appearance lists it once there are two, and choosing it puts
 * the window and the app's own items in its menu in it at once, and keeps it, so the app opens in it again. There is one locale yet, so
 * the build offers the pseudo-locale beside English (ALTHAR_OFFER_PSEUDO, a build with the tests' hooks alone), whose
 * every sentence is marked ⟦like this⟧: what is marked was read from the locale files.
 */

const MARKED = /⟦/

/**
 * The app's own items in its menu, as each system's is built: on a Mac, Computers and Report a Problem among Electron's
 * roles (Edit, View, Window), which it and the system name (main/windows/menu.ts); off one, its File, Edit and View and
 * Computers, the rest roles (main/windows/windowOptions.ts).
 */
const OWN = process.platform === 'darwin' ? ['Computers…', 'Report a Problem…'] : ['File', 'Computers…', 'Edit', 'View']

/** The labels of the app's menu and of each of its menus' items. */
const menu = (electronApp: Awaited<ReturnType<typeof launch>>['electronApp']) =>
  electronApp.evaluate(({ Menu }) =>
    (Menu.getApplicationMenu()?.items ?? []).flatMap((item) => [item.label, ...(item.submenu?.items ?? []).map((one) => one.label)]),
  )

test('chooses a second language in Settings, puts the window and the menu in it at once, and opens in it again', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const env = { ALTHAR_OFFER_PSEUDO: '1' }
  const first = await launch(home, env)
  try {
    const { electronApp, page } = first
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    expect(await menu(electronApp)).toEqual(expect.arrayContaining(OWN))
    expect((await menu(electronApp)).filter((label) => MARKED.test(label))).toEqual([])

    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Appearance' }).click()
    const languages = page.getByRole('main').getByRole('radiogroup', { name: 'Language' })
    await expect(languages.getByRole('radio')).toHaveCount(3)
    await expect(languages.getByRole('radio', { name: 'Match the system' })).toHaveAttribute('aria-checked', 'true')
    await page.screenshot({ path: 'test-results/language-english.png', scale: 'css', animations: 'disabled' })

    // The pseudo-locale, the last of them: the window loads again in it, and the menu is made again in it.
    await languages.getByRole('radio').nth(2).click()
    await expect(page.getByRole('main').getByRole('radiogroup', { name: MARKED }).first()).toBeVisible()
    await expect.poll(async () => (await menu(electronApp)).filter((label) => MARKED.test(label)).length).toBe(OWN.length)
    expect((await menu(electronApp)).filter((label) => OWN.includes(label))).toEqual([])
    // Loaded again, the window lifts its veil once it has started: what is shown under it is what is pictured.
    await still(page)
    await page.screenshot({ path: 'test-results/language-pseudo.png', scale: 'css', animations: 'disabled' })
    expect(JSON.parse(readFileSync(join(home, 'profile', 'desktop.json'), 'utf8'))).toMatchObject({ language: 'pseudo' })
  } finally {
    await first.electronApp.close()
  }

  // Opened again, it is in the language chosen from its first frame, its menu too.
  const again = await launch(home, env)
  try {
    const { electronApp, page } = again
    await expect(page.getByText(MARKED).first()).toBeVisible()
    expect((await menu(electronApp)).filter((label) => MARKED.test(label)).length).toBe(OWN.length)
    await still(page)
    await page.screenshot({ path: 'test-results/language-pseudo-relaunched.png', scale: 'css', animations: 'disabled' })
  } finally {
    await again.electronApp.close()
  }
})
