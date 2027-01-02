import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { CHRISTMAS_ENDS } from '../src/main/system/appIcons'
import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { setClock, watchDock } from './driver/hooks'
import { shootPickerRow } from './driver/internals'

/*
 * Christmas's icons in Settings › Appearance: until 15 January 2027 the six
 * are offered after the six kept all year, and one chosen goes on the Dock;
 * from that day, by the window's clock, they are gone and the one still kept
 * shows as Cobalt. The shots of the picker, light and dark, and of the Dock's
 * own picture are this change's evidence (test-results/christmas-*.png).
 */

const ALL_YEAR = ['Cobalt', 'Lapis', 'Paper', 'Ink', 'Keystone', 'Monolith']
const CHRISTMAS = ['First snow', 'Silent night', 'Jumper', 'Fireside', 'Cranberry', 'Spruce']

const openAppearance = async (page: Win) => {
  await page.keyboard.press('ControlOrMeta+Shift+Comma')
  await page.getByRole('navigation', { name: 'Settings' }).getByRole('button', { name: 'Appearance' }).click()
  return page.getByRole('main').getByRole('radiogroup', { name: 'App icon' })
}

/** The icons offered, by name, once the picker is there. */
const names = async (icons: Loc) => {
  await icons.waitFor()
  return Promise.all((await icons.getByRole('radio').all()).map((radio) => radio.textContent()))
}

test('offers Christmas’s six icons and puts one on the Dock, and from 15 January shows Cobalt in their place', async () => {
  test.skip(process.platform !== 'darwin', 'Only a Mac has a Dock to give an icon')
  // Main's clock is the machine's: once the season is over it offers none of them, as the unit tests show with the date faked.
  test.skip(Date.now() >= CHRISTMAS_ENDS.getTime(), 'Christmas 2026 is over')
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'light', icon: 'first-snow' }))
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()

    const dock = await watchDock(app)
    // The icon's own picture, as main reads it for the Dock.
    const pictureOf = (icon: string) => dock.pictureOf(join(import.meta.dirname, '../resources/icons', `${icon}.png`))

    const icons = await openAppearance(page)
    expect(await names(icons)).toEqual([...ALL_YEAR, ...CHRISTMAS])
    await expect(icons.getByRole('radio', { name: 'First snow' })).toHaveAttribute('aria-checked', 'true')
    await page.still()
    await shootPickerRow(app, 'test-results/christmas-picker-light.png')

    // Fireside, chosen: shown at once, and on the Dock.
    await icons.getByRole('radio', { name: 'Fireside' }).click()
    await expect(icons.getByRole('radio', { name: 'Fireside' })).toHaveAttribute('aria-checked', 'true')
    const fireside = await pictureOf('fireside')
    expect(fireside.length).toBeGreaterThan(0)
    await expect.poll(dock.last).toBe(fireside)
    writeFileSync('test-results/christmas-dock-fireside.png', Buffer.from(fireside, 'base64'))

    // Dark: the picker as it draws there, and Spruce on the Dock.
    await page.getByRole('main').getByRole('radiogroup', { name: 'Light or dark' }).getByRole('radio', { name: 'Dark' }).click()
    await expect.poll(() => page.appearance()).toBe('dark')
    await icons.getByRole('radio', { name: 'Spruce' }).click()
    await expect(icons.getByRole('radio', { name: 'Spruce' })).toHaveAttribute('aria-checked', 'true')
    const spruce = await pictureOf('spruce')
    expect(spruce).not.toBe(fireside)
    await expect.poll(dock.last).toBe(spruce)
    writeFileSync('test-results/christmas-dock-spruce.png', Buffer.from(spruce, 'base64'))
    await page.still()
    await shootPickerRow(app, 'test-results/christmas-picker-dark.png')

    // 15 January 2027, by the window's clock: the six are gone, and Spruce, still kept, shows as Cobalt.
    await setClock(app, new Date(2027, 0, 15, 9))
    await page.reload()
    const after = await openAppearance(page)
    expect(await names(after)).toEqual(ALL_YEAR)
    await expect(after.getByRole('radio', { name: 'Cobalt' })).toHaveAttribute('aria-checked', 'true')
    await page.still()
    await shootPickerRow(app, 'test-results/christmas-picker-after.png')
  } finally {
    await app.close()
  }
})
