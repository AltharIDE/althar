import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * An artifact a lead publishes opens beside the conversation as it arrives (ADR-104), and only then: closed, it stays
 * closed while the talk goes on and when the person comes back to the task, and its line in the thread opens it again.
 * canvases.spec.ts has what a page of one does in its own view.
 */

test('an artifact a lead publishes opens beside the conversation as it arrives, and only then', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = repository(projects)
  writeFileSync(join(repo, 'refunds.md'), '# Refund plan\n\nRefunds share the partner budget.\n')
  const git = (...args: string[]) => execFileSync('git', args, { cwd: repo, env: { ...process.env, ...author } })
  git('add', '.')
  git('commit', '-qm', 'The refund plan')
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Write up the refunds')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)

    await say(page, 'Publish the plan. [lead:canvas-file refunds.md]')
    const panel = page.getByRole('complementary', { name: /refund/i })
    await expect(panel).toBeVisible()
    await expect(panel.getByText('Refunds share the partner budget.')).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/canvas-arrives.png' })

    // Closed, it stays closed: the talk goes on, and the person leaves the task and comes back.
    await panel.getByRole('button', { name: /Close the panel/ }).click()
    await expect(panel).toHaveCount(0)
    await say(page, 'Thanks')
    await expect(page.getByText('echo: Thanks')).toBeVisible()
    await expect(panel).toHaveCount(0)
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    const line = page.getByRole('button', { name: /^Open .*refund.* beside the conversation$/i })
    await expect(line).toBeVisible()
    await expect(panel).toHaveCount(0)

    await line.click()
    await expect(panel.getByText('Refunds share the partner budget.')).toBeVisible()
  } finally {
    await app.close()
  }
})
