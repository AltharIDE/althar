import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

test('the app icons, the Dock’s preview and the apps files open in', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'light' }))
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    const nav = page.getByRole('navigation', { name: 'Settings' })
    await nav.waitFor()
    const main = page.getByRole('main')
    await nav.getByRole('button', { name: 'Appearance' }).click()
    const icons = main.getByRole('radiogroup', { name: 'App icon' })
    await icons.waitFor()
    await icons.scrollIntoViewIfNeeded()
    await page.still()
    await page.screenshot({ path: `test-results/icons-${app.kind}-appearance.png` })
    for (const button of await nav.getByRole('button').all()) {
      const name = (await button.textContent()) ?? ''
      if (!/editor|files|open/i.test(name)) continue
      await button.click()
      await page.still()
      await page.screenshot({ path: `test-results/icons-${app.kind}-${name.replace(/\W+/g, '-')}.png` })
    }
    console.log('SECTIONS ' + (await Promise.all((await nav.getByRole('button').all()).map((one) => one.textContent()))).join(' | '))
  } finally {
    await app.close()
  }
})
