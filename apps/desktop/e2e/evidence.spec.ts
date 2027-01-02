import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * What the task built and the evidence its lead hands as it finishes, in a
 * real window with the fake agent (`[lead:evidence]`): what it built, then a
 * screenshot it saved in its worktree, served from the artifact store, a
 * test run and what it couldn't try; at the top of what the task made, and
 * under its lead's report in the thread, as what it said last; and narrow,
 * the change over what it made. The screenshots it takes are
 * this change's own evidence (test-results/evidence-*.png).
 */

test('shows what the task built and what the lead showed of it: atop its outputs, and as its lead’s result in its thread', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit] [lead:evidence]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()

    // A ready task opens on what it made: what it is at the top, then how it looks, then what it checked.
    await expect(page.getByRole('heading', { name: 'What changed', level: 2 })).toBeVisible()
    await expect(page.getByText('Checkout retries once when the payment call fails')).toBeVisible()
    await expect(page.getByRole('heading', { name: /^What it looks like/i, level: 2 })).toBeVisible()
    await expect(
      page.getByRole('button', { name: /View The retry button after a failed checkout full size/ }).getByRole('img'),
    ).toBeVisible()
    await page.getByRole('button', { name: 'What it printed: The checkout tests' }).click()
    const printed = page.getByText('1 passed')
    await printed.scrollIntoViewIfNeeded()
    await expect(printed).toBeVisible()
    await expect(page.getByText('Not tried against the real payment provider: no sandbox account')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/evidence-outputs.png' })

    // Its screenshot opens full size.
    await page.getByRole('button', { name: /View The retry button after a failed checkout full size/ }).click()
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByRole('img')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/evidence-lightbox.png' })
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // In the conversation, the lead's report is what it said last: what it built, its screenshot large, what it checked
    // and what it couldn't; no card closes the thread (ADR-042).
    await toConversation(page)
    const round = page.getByRole('article').filter({ hasText: 'Checkout retries once when the payment call fails' }).last()
    await expect(round.getByRole('button', { name: /View The retry button after a failed checkout full size/ })).toBeVisible()
    await expect(round.getByText('What it checked')).toBeVisible()
    await expect(round.getByText('Not checked')).toBeVisible()
    await expect(page.getByRole('article', { name: 'What the task built' })).toHaveCount(0)
    await round.scrollIntoViewIfNeeded()
    await page.still()
    await page.screenshot({ path: 'test-results/evidence-thread.png' })
    await round.screenshot({ path: 'test-results/evidence-round.png' })

    // Narrow, as beside the Connect panel: the change first, its button and its files in reach, what it made under it.
    await page.setSize(760, 900, { below: true })
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    const card = page.getByRole('article').filter({ has: page.getByRole('button', { name: /^Review the diff/ }) })
    await expect(card.getByRole('button', { name: /^Merge into/ })).toBeVisible()
    const top = async (one: Loc) => (await one.boundingBox())?.y ?? Number.NaN
    const story = page.getByRole('heading', { name: 'What changed', level: 2 })
    await expect.poll(async () => (await top(story)) - (await top(card))).toBeGreaterThan(0)
    await page.still()
    await page.screenshot({ path: 'test-results/evidence-outputs-narrow.png' })
  } finally {
    await app.close()
  }
})

test('the latest handoff shows all of the task’s pictures as they stand, those an earlier one showed too', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    // Its lead shows a picture as it finishes, and none as it settles what its review found.
    await say(page, 'Add a retry to checkout. [coordinator:plan] [lead:finish] [lead:edit] [lead:evidence] [review:findings]')
    await page.getByRole('button', { name: 'Start now' }).click()
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    const settled = page.getByRole('article').filter({ hasText: 'the README heading names it' }).last()
    await expect(settled.getByRole('button', { name: /View The retry button after a failed checkout full size/ })).toBeVisible()
    await settled.scrollIntoViewIfNeeded()
    await page.still()
    await page.screenshot({ path: 'test-results/evidence-latest.png' })
  } finally {
    await app.close()
  }
})
