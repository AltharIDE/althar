import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject, say, startTask, toConversation } from './support'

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
  const { electronApp, page } = await launch(home)
  try {
    await electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.setSize(1280, 860))
    await openFirstProject(electronApp, page, repository(projects, 'kestrel'))
    const conversation = page.getByRole('region', { name: 'Conversation' })

    // Still being drawn: its chat waits forever.
    await say(page, 'Draw the gift directions. [coordinator:artifact] [lead:wait]')
    const drawing = conversation.getByRole('figure').filter({ hasText: 'Draw the gift directions' })
    await expect(drawing.getByText('Drawing', { exact: true })).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-coordinator-drawing.png', scale: 'css' })
    await drawing.getByRole('button', { name: 'Open', exact: true }).click()
    await expect(page.getByRole('region', { name: 'Its chat' })).toBeVisible()
    await expect(page.getByText('First version')).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-room-drawing.png', scale: 'css' })
    await page.getByRole('button', { name: 'Back to Artifacts' }).click()
    await page.getByRole('radiogroup', { name: 'View' }).getByRole('radio', { name: 'Tasks' }).click()

    // Published: its chat draws boards, and the thread's picture says which version.
    await say(page, 'Sketch the gift boards. [coordinator:artifact] [lead:canvas-boards]')
    const published = conversation.getByRole('figure').filter({ hasText: 'Gift a class' })
    await expect(published.getByText(/^v1/)).toBeVisible()
    await page.screenshot({ path: 'test-results/artifact-coordinator-published.png', scale: 'css' })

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
    await page.screenshot({ path: 'test-results/artifact-lead-thread.png', scale: 'css' })
  } finally {
    await electronApp.close()
  }
})
