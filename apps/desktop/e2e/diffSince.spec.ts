import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Locator, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { backToWork, launch, openFirstProject, projectSettings, startTask, still } from './support'

/*
 * A task's diff where no point but its base can be offered (decisions: desktop-app § A diff since you looked), in a
 * real window with the fake agent: a task that works Local, in the person's own checkout, where Althar keeps no turn's
 * files. Opened again after a look, it opens on the whole change, no choice of what it is measured from in its line,
 * and a line under it says why. Shot light and dark: test-results/diff-since-local-*.png.
 */

/** One part of the window at 1×, light and then dark. */
const shoot = async (page: Page, part: Locator, name: string) => {
  await still(page)
  await part.screenshot({ path: `test-results/diff-since-${name}-light.png`, scale: 'css', animations: 'disabled' })
  await page.emulateMedia({ colorScheme: 'dark' })
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await still(page)
  await part.screenshot({ path: `test-results/diff-since-${name}-dark.png`, scale: 'css', animations: 'disabled' })
  await page.emulateMedia({ colorScheme: 'light' })
  await expect(page.locator('html')).not.toHaveAttribute('data-theme', 'dark')
}

test('a Local task’s diff offers only the whole change, and says why', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, repository(projects))
    await projectSettings(page, 'Tasks')
    const startIn = page.getByRole('main').getByRole('radiogroup', { name: 'New tasks start in' })
    await startIn.getByRole('radio', { name: 'Local' }).click()
    await expect(startIn.getByRole('radio', { name: 'Local' })).toHaveAttribute('aria-checked', 'true')
    await backToWork(page)

    await startTask(page, 'Add a retry to checkout', '[lead:finish] [lead:edit]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()

    // Looked at once: the look is kept, and nothing is said yet, as there is nothing it would have been measured from.
    const changes = page.getByRole('dialog', { name: 'Changes' })
    const review = page.getByRole('button', { name: /^Review the diff/ })
    await review.click()
    await expect(changes).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(changes).toHaveCount(0)

    // Opened again: since the look would be a point, but a folder of the person's own keeps no turn's files.
    await review.click()
    await expect(changes.getByText('Only the whole change: Althar keeps no turns’ files in a folder of your own.')).toBeVisible()
    await expect(changes.getByRole('button', { name: /^since / })).toHaveCount(0)
    await shoot(page, changes, 'local')
  } finally {
    await electronApp.close()
  }
})
