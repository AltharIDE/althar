import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from '@playwright/test'
import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * A project shows with its header whole: Run, which comes with its coordinator's conversation, stands beside the views,
 * so coming in later it would move them from under the pointer, and a press on Settings would open what Run offers.
 */

test('a project opens with its header whole, not before its conversation is read', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    const release = await page.holdRuntime('GetCoordinator')
    await openFirstProject(app, repository(home))
    const views = page.getByRole('radiogroup', { name: 'View' })
    // Its outline stands in its place meanwhile.
    await expect(page.getByLabel('Reading the conversation')).toBeVisible()
    await release()
    await expect(views).toBeVisible()
    // As the views show, so does Run: neither comes in beside the other.
    expect(await page.getByRole('button', { name: 'Run', exact: true }).isVisible()).toBe(true)
  } finally {
    await app.close()
  }
})
