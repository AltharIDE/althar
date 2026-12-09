import { mkdirSync, mkdtempSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { expect, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { chooseFolder, launch, openFirstProject, say, showPanes } from './support'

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
  const { electronApp, page } = await launch(home, { ALTHAR_WORKTREES: '' })
  const row = () => page.getByRole('main')
  const place = () => row().getByRole('button', { name: /^Task folders/ })
  /** The row itself, for its picture: the nearest of the list's rows around the control. */
  const whole = () => place().locator('xpath=ancestor::div[contains(@class, "row")][1]')
  const thisComputer = async () => {
    await page.keyboard.press('ControlOrMeta+Shift+Comma')
    await page
      .getByRole('navigation', { name: 'Settings' })
      .getByRole('button', { name: /^Work on/ })
      .click()
  }
  try {
    await (await electronApp.browserWindow(page)).evaluate((window) => window.setSize(1280, 860))
    await openFirstProject(electronApp, page, repo)
    await showPanes(page, { conversation: true, board: true })

    await thisComputer()
    await expect(place()).toHaveText('WorkspaceAlthar')
    await expect(
      row()
        .getByText(/(GB|TB) (free|left)$/)
        .first(),
    ).toBeVisible()

    await chooseFolder(electronApp, drive)
    await place().click()
    await page.getByRole('menuitem', { name: 'Choose another folder…' }).click()
    await expect(place()).toHaveText('driveAlthar')
    await expect(place()).toHaveAttribute('title', join(drive, 'Althar').replace(home, '~'))
    await whole().screenshot({ path: 'test-results/task-folders-chosen.png', scale: 'css' })
    await place().click()
    await page.getByRole('menu').screenshot({ path: 'test-results/task-folders-menu.png', scale: 'css' })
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
    await page.getByRole('menuitemradio', { name: /^~\/Althar/ }).click()
    await expect(place()).toHaveText('WorkspaceAlthar')
    await expect(row().getByText('1 earlier folder still in ~/drive/Althar')).toBeVisible()
    await whole().screenshot({ path: 'test-results/task-folders-back.png', scale: 'css' })
  } finally {
    await electronApp.close()
  }
})
