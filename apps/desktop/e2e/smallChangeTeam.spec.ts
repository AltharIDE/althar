import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, shown, startTask } from './driver/flows'

/*
 * A small change starts at once, and its card still lets the person pick its team: Change the team… is on its card in the
 * coordinator's thread and, once it is open, on its card in its own, from the moment either appears. A lead's effort
 * saved from the dialog shows on both. Its screenshots (test-results/small-team-*.png) are this change's own evidence.
 */

test('changes the team of a small change from its card', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'light' }))
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    await page.setSize(1200, 800)
    await openFirstProject(app, repository(home))
    // A lead that never ends its turn: the small change is at work while its team changes.
    await say(page, 'Fix a typo in the run menu. [coordinator:plan] [coordinator:plan-small] [lead:wait]')

    // In the coordinator's thread, with no need to open the task first.
    await expect(shown(page, 'Implementing', { exact: true }).first()).toBeVisible()
    const change = page.getByRole('button', { name: 'Change the team…' })
    await expect(change).toBeVisible()
    const coordinatorCard = page.getByRole('article').filter({ has: change })
    await page.mouse.move(1180, 780)
    await page.still()
    await coordinatorCard.screenshot({ path: 'test-results/small-team-coordinator-card.png', animations: 'disabled' })

    await change.click()
    const dialog = page.getByRole('dialog', { name: /team/i })
    await expect(dialog.getByRole('button', { name: 'Start' })).toHaveCount(0)
    await expect(dialog.getByText('From its next turn.')).toBeVisible()
    await dialog.getByRole('button', { name: /^Implement:/ }).click()
    await page.getByRole('radio', { name: 'High', exact: true }).click()
    await page.keyboard.press('Escape')
    await expect(dialog.getByRole('button', { name: /^Implement:/ })).toHaveAttribute('aria-label', /High$/)
    await page.mouse.move(1180, 780)
    await page.still()
    await dialog.screenshot({ path: 'test-results/small-team-dialog.png', animations: 'disabled' })
    await dialog.getByRole('button', { name: 'Save' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(coordinatorCard).toContainText('High')
    await page.mouse.move(1180, 780)
    await page.still()
    await coordinatorCard.screenshot({ path: 'test-results/small-team-coordinator-saved.png', animations: 'disabled' })

    // In its own thread: its card names the team it has now.
    await page.getByRole('button', { name: /Open task/ }).click()
    await expect(shown(page, 'Small change', { exact: true }).first()).toBeVisible()
    await expect(shown(page, /High/).first()).toBeVisible()
    await page.mouse.move(1180, 780)
    await page.still()
    await page.screenshot({ path: 'test-results/small-team-card.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})

test('holds a small change that waits for a free agent while its team is changed, and starts it from the dialog', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'profile'), { recursive: true })
  writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance: 'light' }))
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    await page.setSize(1200, 800)
    await openFirstProject(app, repository(home))
    // One agent at a time, taken by a task that never ends its turn: the small change has to wait for a place.
    await page.getByRole('button', { name: /^Althar settings/ }).click()
    const settings = page.getByRole('dialog', { name: 'Quick settings' })
    const slider = settings.getByRole('slider', { name: 'Agents at once' })
    await slider.focus()
    await page.keyboard.press('Home')
    await expect(slider).toHaveAttribute('aria-valuenow', '1')
    await page.keyboard.press('Escape')
    await expect(settings).toHaveCount(0)
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await startTask(page, 'Occupy the agent', '[lead:wait]')
    await say(page, 'Fix a typo in the run menu. [coordinator:plan] [coordinator:plan-small] [lead:finish]')
    await expect(page.getByText(/^Waiting · 1 agent busy$/)).toBeVisible()

    // Its row in Up next: its team menu opens the same dialog, which holds it while the team is changed.
    const row = page
      .getByRole('region', { name: 'Up next', exact: true })
      .getByRole('listitem')
      .filter({ hasText: 'Fix a typo in the run' })
    await row.hover()
    await row.getByRole('button', { name: 'The team' }).click()
    await page.getByRole('menuitem', { name: 'Change the team…' }).click()
    const dialog = page.getByRole('dialog', { name: /team/i })
    await expect(dialog.getByRole('button', { name: 'Start' })).toBeVisible()
    await page.mouse.move(1180, 780)
    await page.still()
    await dialog.screenshot({ path: 'test-results/small-team-held-dialog.png', animations: 'disabled' })
    await page.screenshot({ path: 'test-results/small-team-held-screen.png', animations: 'disabled' })
    await dialog.getByRole('button', { name: 'Start' }).click()
    await expect(dialog).toHaveCount(0)
  } finally {
    await app.close()
  }
})
