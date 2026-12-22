import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, projectSettings } from './driver/flows'

test('keeps the project web switch across views and shows its privacy trade-off', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-web-setting-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await projectSettings(page, 'Rules')
    const toggle = page.getByRole('switch', { name: 'Reach the web' })
    await expect(toggle).toBeChecked()
    await expect(page.getByText(/Pages could steer a lead into sending private code in a URL/)).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/web-reach-on-light.png' })
    await toggle.click()
    await expect(toggle).not.toBeChecked()
    await projectSettings(page, 'General')
    await projectSettings(page, 'Rules')
    await expect(toggle).not.toBeChecked()
    await page.emulate({ colorScheme: 'dark' })
    await page.still()
    await page.screenshot({ path: 'test-results/web-reach-off-dark.png' })
  } finally {
    await app.close()
  }
})
