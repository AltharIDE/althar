import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, showPanes, startTask } from './driver/flows'

/** Long enough that a few of them are more than a window. */
const LONG = 'words that go on '.repeat(40)

test('a conversation scrolled up is where it was after another tab or a task, and at its end after another face, view or pane', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  const latest = page.getByRole('button', { name: /Latest/ })
  /** Up to its second message, out of the end's reach: the way back down is offered. */
  const goUp = async () => {
    await expect(latest).toHaveCount(0)
    await page.getByRole('button', { name: /^Go to message 2/ }).click()
    await expect(latest).toBeVisible()
  }
  const talk = async (name: string) => {
    const marks = page.getByRole('button', { name: /^Go to message / })
    for (let i = 0; i < 4; i++) {
      await say(page, `${name} ${i} ${LONG}`)
      // The task's own words are the first: a mark for each message, from the second on.
      await expect.poll(() => marks.count()).toBeGreaterThanOrEqual(i + 2)
      // At its end before the next is sent, as it is for a person who types it.
      await page.still()
    }
  }
  try {
    await page.setSize(1300, 860)
    await openFirstProject(app, repository(home))
    await startTask(page, 'First task')
    await showPanes(page, { conversation: true, board: true })

    // The coordinator's.
    await talk('Lead')
    await goUp()
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(page.getByRole('radiogroup', { name: 'View' })).toHaveCount(0)
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(latest).toBeVisible()

    const views = page.getByRole('radiogroup', { name: 'View' })
    await views.getByRole('radio', { name: /^Artifacts/ }).click()
    await expect(latest).toHaveCount(0)
    await views.getByRole('radio', { name: /^Tasks/ }).click()
    await goUp()
    await showPanes(page, { conversation: false, board: true })
    await expect(latest).toHaveCount(0)
    await showPanes(page, { conversation: true, board: true })
    await expect(page.getByRole('button', { name: /^Go to message 2/ })).toBeVisible()
    await expect(latest).toHaveCount(0)

    // A task's.
    const card = page.getByRole('region', { name: 'The project’s work' }).getByRole('button', { name: 'First task', exact: true })
    await card.click()
    const face = (name: RegExp) => page.getByRole('radiogroup', { name: 'Face' }).getByRole('radio', { name })
    await face(/^Conversation/).click()
    await talk('Task')
    await goUp()
    await page.getByRole('button', { name: /^Back to / }).click()
    await card.click()
    await expect(latest).toBeVisible()
    await face(/^Outputs/).click()
    await expect(latest).toHaveCount(0)
    await face(/^Conversation/).click()
    await expect(page.getByRole('button', { name: /^Go to message 2/ })).toBeVisible()
    await expect(latest).toHaveCount(0)
  } finally {
    await app.close()
  }
})
