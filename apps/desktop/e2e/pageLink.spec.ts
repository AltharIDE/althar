import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect } from './driver/driver'
import { openFirstProject, say } from './driver/flows'
import { launchWithPage } from './driver/page'

/* A link in what an agent says: one to this computer opens beside the conversation, any other in the person's browser. */

test('a link of a message’s opens beside its conversation where it is to this computer, else in the browser', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const { app, inside } = await launchWithPage(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repository(home))
    // Nothing answers there: its panel shows, and says so.
    await say(page, 'Compare https://example.com/refunds with http://localhost:9/refunds')
    await expect(page.getByRole('button', { name: 'Copy' }).first()).toBeVisible()
    const panel = page.getByRole('complementary', { name: 'Page' })
    await page.getByRole('link', { name: 'https://example.com/refunds' }).last().click()
    await expect.poll(() => inside.outside()).toEqual(['https://example.com/refunds'])
    await expect(panel).toHaveCount(0)
    await page.getByRole('link', { name: 'http://localhost:9/refunds' }).last().click()
    await expect(panel.getByRole('textbox', { name: 'Address' })).toHaveValue('localhost:9/refunds')
    expect(await inside.outside()).toEqual(['https://example.com/refunds'])
  } finally {
    await app.close()
  }
})
