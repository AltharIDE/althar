import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'

/*
 * The team of a task at work changes from its ••• menu: its plan had no review, so the dialog offers one to add; saved,
 * the thread says what changed. Its screenshots (test-results/team-*.png) are this change's own evidence.
 */

for (const appearance of ['light', 'dark'] as const) {
  test(`changes the team of a running task from its menu, in ${appearance}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'profile'), { recursive: true })
    writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance }))
    const app = await launch(home, {}, { scheme: 'system' })
    const page = app.window
    try {
      await page.setSize(1200, 800)
      await openFirstProject(app, repository(home))
      // A lead that never ends its turn: the task is at work while its team changes.
      await startTask(page, 'Add a retry to checkout', '[lead:wait]')
      await page.getByRole('button', { name: /Open task/ }).click()
      await expect(page.getByRole('button', { name: 'Interrupt the lead', exact: true })).toBeVisible()

      // Sending on another agent commits the composer choice; its pending effort must then match Team too.
      const lead = page.getByRole('button', { name: /^Lead:/ })
      await lead.click()
      await page.getByRole('radio', { name: /, via Codex\b/ }).click()
      await page.keyboard.press('Escape')
      await say(page, 'Keep working on the retry.')
      await expect(page.getByText('Switched from Claude Code to Codex.')).toBeVisible()
      await lead.click()
      await expect(page.getByRole('radio', { name: /, via Codex\b/ })).toHaveAttribute('aria-checked', 'true')
      await page.getByRole('radio', { name: 'High', exact: true }).click()
      await page.keyboard.press('Escape')
      await expect(lead).toHaveAttribute('aria-label', /High$/)

      await page.getByRole('button', { name: 'More for this task' }).click()
      const menu = page.getByRole('menu')
      await expect(menu.getByRole('menuitem', { name: 'Change the team…' })).toBeVisible()
      await expect(menu.getByRole('menuitem', { name: 'Skip the review' })).toHaveCount(0)
      await page.mouse.move(1180, 780)
      await page.still()
      await menu.screenshot({ path: `test-results/team-menu-${appearance}.png`, animations: 'disabled' })
      await menu.getByRole('menuitem', { name: 'Change the team…' }).click()

      const dialog = page.getByRole('dialog', { name: /team/i })
      await expect(dialog.getByRole('button', { name: /^Implement:/ })).toHaveAttribute('aria-label', /High$/)
      await dialog.getByRole('button', { name: /^Implement:/ }).click()
      await expect(page.getByRole('radio', { name: /, via Codex\b/ })).toHaveAttribute('aria-checked', 'true')
      await page.keyboard.press('Escape')
      await expect(dialog.getByRole('button', { name: 'Add a review' })).toBeVisible()
      await expect(dialog.getByText('From its next turn.')).toBeVisible()
      await expect(dialog.getByRole('button', { name: 'Start' })).toHaveCount(0)
      await dialog.getByRole('button', { name: 'Add a review' }).click()
      await dialog.getByRole('button', { name: /^Review:/ }).click()
      await page.getByRole('button', { name: 'Remove from this step' }).click()
      await expect(dialog.getByText('No review')).toBeVisible()
      await dialog.screenshot({ path: `test-results/team-no-review-${appearance}.png`, animations: 'disabled' })
      await dialog.getByRole('button', { name: 'Add a review' }).click()
      await page.mouse.move(1180, 780)
      await page.still()
      await dialog.screenshot({ path: `test-results/team-dialog-${appearance}.png`, animations: 'disabled' })

      await dialog.getByRole('button', { name: 'Save' }).click()
      await expect(dialog).toHaveCount(0)
      await expect(page.getByText(/^You changed the review to /)).toBeVisible()
      await expect(lead).toHaveAttribute('aria-label', /High$/)
      await lead.click()
      await expect(page.getByRole('radio', { name: /, via Codex\b/ })).toHaveAttribute('aria-checked', 'true')
      await page.keyboard.press('Escape')
      await page.mouse.move(1180, 780)
      await page.still()
      await page.screenshot({ path: `test-results/team-saved-${appearance}.png`, animations: 'disabled' })
    } finally {
      await app.close()
    }
  })
}
