import { mkdirSync, mkdtempSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, say, showPanes } from './driver/flows'

/*
 * Where new tasks' folders go (DEV-145), in a real window with the fake
 * agent: Settings › Work on this computer says the default as Home › Althar;
 * another folder chosen from the system's picker goes in at once as
 * drive › Althar, Althar's own folder made in it; a task started then has its
 * folder there, while the runtime runs on, with no restart; and the menu
 * takes it back to the default. The screenshots are this change's own
 * evidence (test-results/task-folders-*.png).
 */

const TITLE = 'Sketch a status page'

test('chooses where new tasks’ folders go, and a task started next has its folder there', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const drive = join(home, 'drive')
  mkdirSync(drive)
  // Nothing set outside Althar: the person's choice decides.
  const app = await launch(home, { ALTHAR_WORKTREES: '' })
  const page = app.window
  const row = () => page.getByRole('main')
  const place = () => row().getByRole('button', { name: /^Task folders/ })
  const thisComputer = async () => {
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /^Work on/ })
      .click()
  }
  try {
    await page.setSize(1280, 860)
    await openFirstProject(app, repo)
    await showPanes(page, { conversation: true, board: true })

    await thisComputer()
    await expect(place()).toHaveText(/^Home\s*Althar$/)
    await expect(
      row()
        .getByText(/(GB|TB) (free|left)$/)
        .first(),
    ).toBeVisible()

    await app.chooseFolder(drive)
    await place().click()
    await page.getByRole('menuitem', { name: 'Choose another folder…' }).click()
    await expect(place()).toHaveText(/^drive\s*Althar$/)
    await row().screenshot({ path: 'test-results/task-folders-chosen.png' })
    await place().click()
    // Where it is, whole: from home by ~, but on Windows, which has no such word for it.
    const said = (path: string) => (process.platform === 'win32' ? path : path.replace(home, '~'))
    const chosen = said(join(drive, 'Althar'))
    await expect(page.getByRole('menuitemradio', { checked: true })).toContainText(chosen)
    await page.getByRole('menu').screenshot({ path: 'test-results/task-folders-menu.png' })
    await page.keyboard.press('Escape')

    // A task started now has its folder in the chosen place, from the runtime that was already running.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: 'Close Settings' }).click()
    await page
      .getByRole('navigation', { name: 'Projects' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    await say(page, `${TITLE} [coordinator:start] [lead:commit] [lead:finish]`)
    const work = page.getByRole('region', { name: 'The project’s work' })
    await expect(work.getByText('Finished', { exact: true })).toBeVisible()
    const database = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
    try {
      const path = database
        .prepare(`SELECT w.path FROM folders w JOIN tasks k ON k.id = w.task_id WHERE k.title = ? AND w.kind IS NULL`)
        .get(TITLE)?.path
      expect(String(path).startsWith(realpathSync(join(drive, 'Althar')))).toBe(true)
    } finally {
      database.close()
    }

    // Back to the default from the menu, at once.
    await thisComputer()
    await place().click()
    await page
      .getByRole('menuitemradio')
      .filter({ hasText: said(join(home, 'Althar')) })
      .click()
    await expect(place()).toHaveText(/^Home\s*Althar$/)
    await expect(row().getByText(`1 earlier folder still in ${chosen}`)).toBeVisible()
    await row().screenshot({ path: 'test-results/task-folders-back.png' })
  } finally {
    await app.close()
  }
})
