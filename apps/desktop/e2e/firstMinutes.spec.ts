import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { terminalKeys } from './driver/edges'
import { openFirstProject, pastTheTour, startTask, toConversation } from './driver/flows'

/*
 * A person's first minutes, where their name, and so their home, their profile and their tasks' folders, has a space and
 * letters that aren't Latin, as does the project's own folder: an agent signed in, the first project from its folder, a
 * task that changes it, a terminal in the task's folder, and Althar quit and opened again, all of it there.
 */

const TITLE = 'Add a retry to checkout'

/** The task's folder, as the store has it. */
const folderOf = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    const path = store
      .prepare(`SELECT w.path FROM folders w JOIN tasks k ON k.id = w.task_id WHERE k.title = ? AND w.kind IS NULL AND w.made_by IS NULL`)
      .get(TITLE)?.path
    if (typeof path !== 'string') throw new Error(`No folder for ${TITLE}`)
    return path
  } finally {
    store.close()
  }
}

test('the first minutes go well under a home and a project named with spaces and letters that aren’t Latin', async () => {
  const home = mkdtempSync(join(tmpdir(), 'Éva 山田 '))
  const projects = join(home, 'Мои проекты')
  mkdirSync(projects)
  const repo = repository(projects, 'kávé 店')
  const name = basename(repo)
  const outputs = async (page: Win) => {
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    await expect(page.getByText('change.txt', { exact: true }).filter({ visible: true }).first()).toBeVisible()
  }

  let app = await launch(home)
  try {
    let page = app.window
    // An agent on this computer, signed in.
    await pastTheTour(page)
    const agents = page.getByRole('list', { name: /^Agents on / })
    await expect(agents.getByRole('listitem').filter({ hasText: 'Claude Code' }).getByText('Signed in')).toBeVisible()

    // The first project, from its folder, by its name.
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name, level: 1 })).toBeVisible()

    // A task: its lead's change is committed in a folder of its own, and shows.
    await startTask(page, TITLE, '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await outputs(page)
    const folder = folderOf(home)
    expect(existsSync(join(folder, 'change.txt'))).toBe(true)
    expect(execFileSync('git', ['status', '--porcelain'], { cwd: folder, encoding: 'utf8' })).toBe('')

    // Its terminal opens in that folder, and takes the person's own letters.
    await toConversation(page)
    const line = page.getByLabel('Runs and terminals', { exact: true })
    await line.getByRole('button', { name: /^New terminal/ }).click()
    const drawer = page.getByRole('region', { name: 'Runs and terminals drawer' })
    await expect(terminalKeys(app, drawer)).toBeFocused()
    await page.keyboard.type('echo hi > "kész 漢.txt"\n')
    await expect.poll(() => existsSync(join(folder, 'kész 漢.txt'))).toBe(true)
    await page.screenshot({ path: 'test-results/first-minutes.png' })

    // Quit, and opened again: the project and the task's change are there.
    await app.close()
    app = await launch(home)
    page = app.window
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: new RegExp(`^${name}`) })
      .click()
    // Where the person was, the task; or the project's work, with the way into it.
    const task = page.getByRole('radiogroup', { name: 'Face' }).filter({ visible: true })
    const open = page.getByRole('button', { name: /Open task/ }).filter({ visible: true })
    await expect(task.or(open).first()).toBeVisible()
    if (!(await task.isVisible())) await open.first().click()
    await outputs(page)
    await page.screenshot({ path: 'test-results/first-minutes-again.png' })
  } finally {
    await app.close()
  }
})
