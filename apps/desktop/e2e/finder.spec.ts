import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from '@playwright/test'
import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

test('searches real task text and files, morphs into actions without emptying, and keeps the coordinator draft', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-search-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    const dialog = page.getByRole('dialog', { name: 'Search' })
    const field = dialog.getByRole('combobox')
    // Closed, it gives the keys back to where they were: what the person was writing goes on.
    const writing = page.getByRole('textbox', { name: 'Tell the coordinator something' })
    await writing.click()
    await page.keyboard.press('ControlOrMeta+k')
    await expect(field).toBeFocused()
    await field.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(writing).toBeFocused()
    await page.keyboard.press('ControlOrMeta+k')
    await field.fill('retry')
    const task = dialog.getByRole('option', { name: /Add a retry to checkout/ }).first()
    await expect(task).toBeVisible()
    await expect(task).toHaveAttribute('aria-selected', 'true')
    await dialog.screenshot({ path: 'test-results/search-light.png' })
    // Before the end of the words → moves the caret, and the row stays as it was.
    await field.press('ArrowLeft')
    await field.press('ArrowRight')
    await expect(dialog.getByRole('option', { name: 'Copy', exact: true })).toHaveCount(0)
    // At their end → lists the chosen row's actions; pressed while the index is still ranking again, it waits for the top hit, as Enter does.
    await field.press('ArrowRight')
    await expect(dialog.getByRole('option', { name: 'Copy', exact: true })).toBeVisible()
    // No real row or chip is hidden for the length of a spring: the row whose actions these are is the field's chip.
    await expect(dialog.getByText('Add a retry to checkout').first()).toBeVisible()
    await field.press('Escape')
    await expect(task).toBeVisible()
    await field.press('Enter')
    await expect(dialog).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Rename: Add a retry to checkout', exact: true })).toBeVisible()
    await page.keyboard.press('ControlOrMeta+k')
    await field.fill('/README')
    await expect(dialog.getByRole('option', { name: /README/ }).first()).toBeVisible()
    await field.press('Escape')
    await field.press('Escape')
    await page.emulate({ colorScheme: 'dark', reducedMotion: 'reduce' })
    await page.keyboard.press('ControlOrMeta+k')
    await field.fill('retry')
    await expect(task).toBeVisible()
    await dialog.screenshot({ path: 'test-results/search-dark.png' })
    await field.press('Tab')
    await field.fill('Why do we retry checkout?')
    await expect(dialog.getByText('Related passages', { exact: true })).toBeVisible()
    await expect(task).toBeVisible()
    await dialog.screenshot({ path: 'test-results/search-question-dark.png' })
    await field.press('Enter')
    await expect(dialog).toHaveCount(0)
    await expect(page.getByRole('textbox', { name: 'Tell the coordinator something' })).toHaveValue(/Why do we retry checkout\?/)
  } finally {
    await app.close()
  }
})
