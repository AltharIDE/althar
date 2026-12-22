import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

/*
 * The home, once there are projects: a place to ask, what waits on you, what is
 * in progress, and what the loop did, across projects, with the projects beside
 * it. What else its window holds is home.spec.ts.
 */

/** A title as long as the coordinator drafts them (60 characters at most), which the home's rows end in an ellipsis. */
const LONG = 'Show other players walking around with their names over them'

test('comes back to what runs and what waits across projects, with the projects beside it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const halyard = repository(home, 'halyard')
  const app = await launch(home)
  const page = app.window
  const tabs = page.getByRole('navigation', { name: 'Projects' })
  try {
    // A task that keeps working in one project.
    await openFirstProject(app, kestrel)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await startTask(page, LONG, '[lead:wait]')
    await expect(page.getByText('Running', { exact: true }).first()).toBeVisible()
    await tabs.getByRole('button', { name: /^Home/ }).click()

    // The home has it running in its project, at the side, and nothing in the middle asks for you: the place to ask is all there is.
    const projects = page.getByRole('complementary', { name: 'Projects' })
    await expect(projects.getByRole('button', { name: /^kestrel.*1 task in progress/ })).toBeVisible()
    await expect(page.getByRole('textbox', { name: 'Ask anything' })).toBeVisible()
    await expect(page.getByRole('region', { name: 'Needs you' })).toHaveCount(0)

    // Another project, made in a tab of its own from the home, with a task that is soon ready.
    await page.getByRole('complementary', { name: 'Projects' }).getByRole('button', { name: 'New project' }).click()
    await page.getByRole('textbox', { name: 'Name' }).fill('halyard')
    await page
      .getByRole('radiogroup', { name: 'Where its code comes from' })
      .getByRole('radio', { name: /^A folder/ })
      .click()
    await app.chooseFolder(halyard)
    await page.getByRole('button', { name: 'Choose a folder…' }).click()
    await expect(page.getByRole('region', { name: 'Its folders' }).getByText('halyard', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /^Create halyard/ }).click()
    await expect(page.getByRole('heading', { name: 'halyard', level: 1 })).toBeVisible()
    await startTask(page, 'Name the limits better', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true }).first()).toBeVisible()
    await tabs.getByRole('button', { name: /^Home/ }).click()

    // Ready to accept is what needs you, under its project's name; what the lead did is under the line of what happened since you looked.
    await expect(page.getByRole('heading', { name: 'halyard', level: 3 })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Name the limits better', level: 4 })).toBeVisible()
    await page.getByRole('button', { name: /since you looked/ }).click()
    await expect(page.getByText('Implement finished')).toBeVisible()
    await expect(projects.getByRole('button', { name: /^halyard/ })).toBeVisible()
    await page.screenshot({ path: 'test-results/home.png' })

    // Review opens the task itself, which leaves the home.
    await page.getByRole('button', { name: 'Review' }).click()
    await expect(page.getByRole('button', { name: 'Merge into main' })).toBeVisible()
    await expect(projects).toHaveCount(0)
    await page.screenshot({ path: 'test-results/home-task.png' })
    await page.getByRole('button', { name: 'Merge into main' }).click()
    // Back at the home, what was accepted no longer waits on you.
    await tabs.getByRole('button', { name: /^Home/ }).click()
    await expect(page.getByRole('heading', { name: 'Name the limits better', level: 4 })).toHaveCount(0)
  } finally {
    await app.close()
  }
})
