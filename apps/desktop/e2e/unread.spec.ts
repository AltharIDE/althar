import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { expect, launch } from './driver/driver'
import { startupProfile } from './startupProfile'

/*
 * A project whose conversation can't be read: its board shows as ever, and where the conversation would be the window
 * says why, with Try again, rather than nothing. The profile's projects have tasks but no coordinator to read.
 */

test('a project whose conversation can’t be read says why where it would be, and reads it again when asked', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  await startupProfile(home)
  const app = await launch(home)
  const page = app.window
  try {
    await page.getByRole('button', { name: /quiet projects/ }).click()
    await page
      .getByRole('button', { name: /^Project 7\b/ })
      .last()
      .click()
    await expect(page.getByText('Task 1', { exact: true })).toBeVisible()
    const again = page.getByRole('button', { name: 'Try again', exact: true })
    await expect(page.getByText("That project isn't there any more.")).toBeVisible()
    await expect(again).toBeVisible()
    // Asked for again, it still isn't there, and still says so.
    await again.click()
    await expect(again).toBeEnabled()
    await expect(page.getByText("That project isn't there any more.")).toBeVisible()
    // The project's other rooms have nothing to say of it.
    await page.getByText('Automations', { exact: true }).first().click()
    await expect(page.getByRole('heading', { name: 'Automations' })).toBeVisible()
    await expect(page.getByText("That project isn't there any more.")).toHaveCount(0)
  } finally {
    await app.close()
  }
})
