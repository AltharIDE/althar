import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, startTask, toConversation } from './driver/flows'

/*
 * A message waiting its turn, taken back to be changed (Edit): its words are in the composer, which has the focus with its
 * caret after them, so what is typed next goes on from them. In the coordinator's thread and a task's, whose stop button
 * says whose turn it ends.
 */

test('Edit puts a queued message in the composer with the focus, its caret after the words', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  const goesOn = async (agent: string) => {
    await expect(page.getByRole('button', { name: `Interrupt the ${agent}`, exact: true })).toBeVisible()
    await say(page, 'Then the docs')
    const queue = page.getByRole('region', { name: /queued/i })
    await expect(queue).toContainText('Then the docs')
    await queue.getByRole('button', { name: 'Edit', exact: true }).click()
    const box = page.getByRole('textbox', { name: /queue/ })
    await expect(box).toHaveValue('Then the docs')
    await expect(box).toBeFocused()
    await page.keyboard.type(', and the changelog')
    await expect(box).toHaveValue('Then the docs, and the changelog')
  }
  try {
    await openFirstProject(app, repository(home))
    await say(page, 'Why is checkout slow? [answers-after:60s]')
    await goesOn('coordinator')
    await page.getByRole('textbox', { name: /queue/ }).fill('')
    await page.getByRole('button', { name: 'Interrupt the coordinator', exact: true }).click()
    await startTask(page, 'Add a retry to checkout', '[lead:wait]')
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await goesOn('lead')
  } finally {
    await app.close()
  }
})
