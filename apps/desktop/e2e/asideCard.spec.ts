import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask } from './driver/flows'

/*
 * An aside the coordinator starts, in its thread, in a real window with the
 * fake agent: its own card, beside a task's, says it is an aside on Scratch
 * with its result and no steps, and opens over the coordinator's
 * conversation. The screenshots are this change's evidence
 * (test-results/aside-card-*.png).
 */

test('an aside the coordinator starts has its own card in its thread, beside a task’s, and opens in place', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    const thread = page.getByRole('region', { name: 'Conversation', exact: true }).filter({ visible: true })

    // A task, with its steps, and then an aside.
    await startTask(page, 'Backfill idempotency keys on old refunds', '[lead:slowly] [lead:finish] [lead:edit]')
    await say(page, 'What does the release script do with tags? [coordinator:start] [lead:finish]')

    const task = thread.getByRole('article').filter({ hasText: 'Backfill idempotency keys on old refunds' }).last()
    const aside = thread.getByRole('article').filter({ hasText: 'Aside on Scratch' }).last()
    await expect(task.getByRole('button', { name: /Open task/ })).toBeVisible()
    await expect(aside).toContainText('What does the release script do with tags')
    await expect(aside.getByText('Implement')).toHaveCount(0)
    await expect(aside.getByText(/^Ready$/)).toBeVisible()
    // Its answer is its lead's report, not what its lead said after reporting it.
    await expect(aside).toContainText('Did the task.')
    await expect(aside).not.toContainText('Althar has your summary')

    await page.setSize(1100, 900)
    await page.still()
    await page.screenshot({ path: 'test-results/aside-card-in-thread.png', animations: 'disabled' })

    // Its way in opens it where its pill does, over the coordinator's conversation, not as a task's screen.
    await aside.getByRole('button', { name: /Open aside|Answer/ }).click()
    const pills = page.getByRole('tablist', { name: 'Conversations' }).filter({ visible: true })
    await expect(pills.getByRole('tab', { name: /What does the release script do with tags/ })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('heading', { name: /What does the release script do with tags/, level: 1 })).toHaveCount(0)
    await page.still()
    await page.screenshot({ path: 'test-results/aside-card-opened.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})
