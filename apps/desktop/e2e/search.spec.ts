import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from '@playwright/test'
import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'
import { chipShown, leadRound, pageErrors } from './driver/internals'

test('brings the person to the block that holds a sentence the lead said, and hides no row as the finder morphs', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-search-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  const errors = pageErrors(app)
  try {
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    // What a lead said is found by the id search carries: its round names every message it shows.
    const round = leadRound(app)
    await round.read()
    await page.keyboard.press('ControlOrMeta+k')
    const dialog = page.getByRole('dialog', { name: 'Search' })
    const field = dialog.getByRole('combobox')
    await field.fill('retry')
    const task = dialog.getByRole('option', { name: /Add a retry to checkout/ }).first()
    await expect(task).toBeVisible()
    // No real row or chip is hidden for the length of a spring.
    await field.press('ArrowRight')
    await expect(dialog.getByRole('option', { name: 'Copy', exact: true })).toBeVisible()
    // The words that found it are gone from the field: what is typed now finds among its actions.
    await expect(field).toHaveValue('')
    await chipShown(app, 'Add a retry to checkout')
    await field.press('Escape')
    await expect(task).toBeVisible()
    await field.press('Enter')
    await expect(dialog).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Rename: Add a retry to checkout', exact: true })).toBeVisible()
    // Searching a sentence the lead said brings the person to the block that holds it, and focuses it.
    const sentence = (await round.lastSaid()).split(/\s+/).slice(0, 4).join(' ')
    await page.keyboard.press('ControlOrMeta+k')
    await field.fill(`"${sentence}`)
    await dialog.getByRole('option').first().waitFor()
    await field.press('Enter')
    await expect(dialog).toHaveCount(0)
    await round.focused(sentence)
    expect(errors).toEqual([])
  } finally {
    await app.close()
  }
})
