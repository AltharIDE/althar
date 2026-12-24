import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * An artifact where it shows (ADR-104), in a real window with the fake agents:
 * asked for from the coordinator, and from a task's lead, each thread shows it
 * as a picture under what was said. One whose chat is still drawing shows the
 * first minutes' drawing in the thread and in its room; once its chat has
 * published boards, the picture says so, and Open goes to its room. The
 * screenshots are this change's own evidence (test-results/artifact-*.png).
 */

test('shows an artifact in the coordinator’s thread and a lead’s, drawing and then published', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 860)
    await openFirstProject(app, repository(projects, 'kestrel'))
    const conversation = page.getByRole('region', { name: 'Conversation' })

    // Still being drawn: its chat waits forever.
    await say(page, 'Draw the gift directions. [coordinator:artifact] [lead:wait]')
    const drawing = conversation.getByRole('figure').filter({ hasText: 'Draw the gift directions' })
    await expect(drawing.getByText('Drawing', { exact: true })).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-coordinator-drawing.png' })
    await drawing.getByRole('button', { name: 'Open', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Its chat' })).toBeVisible()
    await expect(page.getByText('First version')).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-room-drawing.png' })
    await page.getByRole('button', { name: 'Back to Artifacts' }).click()
    await page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: 'Tasks' }).click()

    // Published: its chat draws boards, and the thread's picture says which version.
    await say(page, 'Sketch the gift boards. [coordinator:artifact] [lead:canvas-boards]')
    const published = conversation.getByRole('figure').filter({ hasText: 'Gift a class' })
    await expect(published.getByText(/^v1/)).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-coordinator-published.png' })

    // From a task's lead: the same picture in its thread, under what it said. Its lead finishes its step once it has started
    // the artifact: one that never did would be handed on to another agent, which would start it again from its brief.
    await startTask(page, 'Sell gift cards', '[lead:artifact] [lead:finish]')
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    await toConversation(page)
    const own = page.getByRole('figure').filter({ hasText: 'Store screens' })
    await expect(own).toBeVisible()
    await expect(own.getByText(/^v1/)).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-lead-thread.png' })
  } finally {
    await app.close()
  }
})

/** A drawing of 360 × 200, as a PNG. */
const DRAWING =
  'iVBORw0KGgoAAAANSUhEUgAAAWgAAADICAMAAADyUIu9AAADAFBMVEXE1r4oUDz6+vUAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABGNcPZAAABdklEQVR42u3cMQ5DMQhEwSz3P3TKNJFSfYzJvBOgKS3w6yVJkiRJkiRJkiRJkiRJkiRJkiRJkvSj0vdAgwYNGjRo0KBBgwYNGjRo0KBBgwYNGjRo0KBBgwYNGjRo0KBBgwYNGjRo0KBB95VPoBuQB2Gvg873QHcoT7BeBZ3MlV4End+B7nE+Kb0GOpktvQU6GS69BDqZLr0DOhkvvQI6mS+9ATq5QHoBdHKDNGjQzzmfkL4eOrlDGjRo0JOgk0ukQYN+1LldGjRo0KD/Djq5Rho0aNCgQYMGDRo0aNCgQYP21gEaNGjQoIdJF2jQ9jpAgwa9Bdo26WTpAg3aDQtoV1kzpQt0i3SBbpEu0C3SBbpFukC3SBfoDuqjs62C9kvYeevjc62D9pPjKewhEy2Fnhdo0KBBgwYNGjRo0KBBgwYNGjRo0KBBgwYNGjRo0KBBgwYNGjRo0KBBgwYNGvRfQEuSJEmSJEmSJEmSJEmSJEmSJEmS1NcbeD7+Ruwe7OgAAAAASUVORK5CYII='

test('shows an artifact that is a picture as itself, in the thread that started it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const repo = repository(projects, 'kestrel')
  writeFileSync(join(repo, 'plan.png'), Buffer.from(DRAWING, 'base64'))
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', ...args], { cwd: repo })
  git('add', '.')
  git('commit', '-q', '-m', 'A plan')
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1280, 860)
    await openFirstProject(app, repo)
    // The coordinator passes its chat no file's name, so its chat is asked for the file in its room.
    await say(page, 'Draw the plan. [coordinator:artifact]')
    const thread = page.getByRole('region', { name: 'Conversation' })
    await thread.getByRole('figure').filter({ hasText: 'Draw the plan' }).getByRole('button', { name: 'Open', exact: true }).click()
    const words = page.getByRole('region', { name: 'Its chat' }).getByRole('textbox')
    await words.click()
    await words.fill('Publish it. [lead:canvas] [lead:canvas-file plan.png]')
    await words.press('Enter')
    await expect(page.getByRole('complementary', { name: 'plan' })).toBeVisible()
    await page.getByRole('button', { name: 'Back to Artifacts' }).click()
    await page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: 'Tasks' }).click()
    const shown = thread.getByRole('figure').filter({ hasText: /v1/ })
    await expect(shown).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/artifact-picture.png' })
  } finally {
    await app.close()
  }
})
