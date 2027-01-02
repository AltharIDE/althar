import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

/*
 * Going back to the home, from a project's tab or from a task, is instant:
 * the window shows the home it kept (`KeptScreens`), never the outline of
 * one being read; the first visit too, as the window reads the home ahead.
 * Each is shown with the runtime held, as one too busy to answer would be,
 * as going back to a project's tab is (`switching.spec.ts`): what shows can
 * only be what the window had. For a home with work running and work
 * waiting.
 */

/** What the outline of the home being read is called, as `WorkspacePending` says. */
const READING = 'Reading what waits and what runs'

test('going back to the home shows the home it kept, without the outline', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const app = await launch(home)
  const project = app.window.getByRole('heading', { name: 'kestrel', level: 1 })
  // The home's side list of projects, which shows once the home does.
  const projects = app.window.getByRole('complementary', { name: 'Projects' })
  const toHome = () => app.window.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
  try {
    await openFirstProject(app, kestrel)
    await expect(project).toBeVisible()
    // Its address: its tab goes back to the task last open in it, and each return starts on the project itself.
    const at = (await app.window.address()).split('?')[0] ?? ''
    // Work running, and work waiting on the person, so the home has something of each.
    for (const title of ['Add a retry to checkout', 'Name the limits better', 'Log the refunds'])
      await startTask(app.window, title, '[lead:wait]')
    await startTask(app.window, 'Tidy the receipts', '[lead:finish] [lead:edit]')
    await expect(app.window.getByText('Ready', { exact: true }).first()).toBeVisible()
    const outlined = await app.window.watch(READING)

    // The home, the first time, with the runtime held: read ahead, it shows at once, as it was read, and catches up with what
    // waits once the runtime answers.
    let release = await app.window.holdRuntime()
    await toHome()
    await expect(projects).toBeVisible()
    await release()
    await expect(app.window.getByRole('heading', { name: 'Tidy the receipts', level: 4 })).toBeVisible()
    const kept = await projects.held()

    // A task, opened from the home: its address, to go back to it.
    await app.window.getByRole('button', { name: 'Review' }).click()
    await expect(projects).toBeHidden()
    const task = await app.window.address()

    // To the home from the task, then from the project's tab, each with the runtime held: the home it kept, each time.
    for (const from of [task, at]) {
      await app.window.go(from)
      await expect(projects).toBeHidden()
      release = await app.window.holdRuntime()
      await toHome()
      await expect(projects).toBeVisible()
      expect(await kept()).toBe(true)
      await release()
    }
    // Answered again, the home is still the one kept, and its outline never showed.
    await expect(app.window.getByRole('heading', { name: 'Tidy the receipts', level: 4 })).toBeVisible()
    expect(await kept()).toBe(true)
    expect(await outlined()).toBe(false)
  } finally {
    await app.close()
  }
})
