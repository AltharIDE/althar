import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'

/*
 * A task is read as it is pressed, before the click (`intent.ts`): one
 * pressed once and let go of elsewhere, so never opened, opens at its first
 * click though the runtime is asked for no thread's head any more, as one
 * too busy to answer would be.
 */

test('a task pressed before opens at its first click on what was read then', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await startTask(page, 'Fix the retry', '[lead:ask]')
    await expect(page.getByRole('button', { name: '1 needs you' })).toBeVisible()
    const card = page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: 'Fix the retry', exact: true })
    // The card comes in from the side: measured before it rests, the press would land beside it.
    await page.still()
    const at = (await card.boundingBox())!
    await page.mouse.move(at.x + 20, at.y + at.height / 2)
    await page.mouse.down()
    await page.mouse.move(4, 400)
    await page.mouse.up()
    // Asked for after the task was, so the task is read once this is answered.
    await say(page, 'Anything else?')
    await expect(page.getByRole('article', { name: 'Coordinator' }).filter({ hasText: 'Anything else?' })).toBeVisible()
    await expect(page.getByRole('radiogroup', { name: 'Face' })).toHaveCount(0)
    const outlined = await page.watch('Reading the conversation')
    const release = await page.holdRuntime('GetThread')
    await card.click()
    await expect(page.getByRole('radiogroup', { name: 'Face' })).toBeVisible()
    await expect(page.getByText('Which database should the cache use?').filter({ visible: true }).first()).toBeVisible()
    expect(await outlined()).toBe(false)
    await release()
  } finally {
    await app.close()
  }
})
