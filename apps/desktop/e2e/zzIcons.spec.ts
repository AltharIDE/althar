import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

for (const look of ['light', 'dark'] as const)
 test(`the app icons, the Dock’s preview and the apps files open in, ${look}`, async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: look }))
  const app = await launch(home, { ALTHAR_QUIET: '0' }, { scheme: 'system', scale: 2 })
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
    await page.screenshot({ path: `test-results/icons-${app.kind}-${look}-appearance.png` })
    for (const button of await nav.getByRole('button').all()) {
      const name = (await button.textContent()) ?? ''
      if (!/editor/i.test(name)) continue
      await button.click()
      await new Promise((done) => setTimeout(done, 3000))
      await page.still()
      await page.screenshot({ path: `test-results/icons-${app.kind}-${look}-${name.replace(/\W+/g, '-')}.png` })
    }
    console.log('SECTIONS ' + (await Promise.all((await nav.getByRole('button').all()).map((one) => one.textContent()))).join(' | '))
  } finally {
    await app.close()
  }
})
