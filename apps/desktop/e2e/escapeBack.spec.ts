import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask, toConversation } from './driver/flows'

// A press on a page's own words focuses nothing, so Escape still goes back; and what was opened over a task, once closed,
// leaves the task its keys.
test('Escape goes back from a task after a press on its words, and its keys work once Changes is closed', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)

    await page.keyboard.press('ControlOrMeta+d')
    const changes = page.getByRole('dialog', { name: 'Changes' })
    await expect(changes).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(changes).toHaveCount(0)
    await page.blur()
    await page.keyboard.press('o')
    await expect(page.getByRole('radio', { name: /^Outputs/ })).toBeChecked()
    await page.keyboard.press('c')
    await expect(page.getByRole('radio', { name: /^Conversation/ })).toBeChecked()

    await page.getByText('The task ends on its branch.').click()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('button', { name: 'More for this task' })).toHaveCount(0)
  } finally {
    await app.close()
  }
})
