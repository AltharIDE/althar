import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { type ElectronApplication, expect, type Page, test } from '@playwright/test'

import { taskLinkOf } from '@althar/contracts'

import { repository } from '../tests/repository'
import { launch, openFirstProject, sizeWindow, startTask, still } from './support'

/*
 * A link that opens a task (althar://task), in the built app: Copy link on a task's menu copies a link holding its two ids
 * and says "Link copied" at once; the link, handed to the running app as a second launch hands its arguments, brings the
 * window to that task's thread, from wherever it was, and changes nothing; and a link to a task Althar hasn't says so over
 * the window, with the project's board where the project is here. Each shot is taken light and dark
 * (test-results/task-links-*.png).
 */

/** A second launch of Althar on `link`, as Windows and Linux hand its arguments to the one running. */
const openedAgain = (electronApp: ElectronApplication, link: string) =>
  electronApp.evaluate(({ app }, argv) => void app.emit('second-instance', {}, argv, ''), ['althar', link])

/** The window light, then dark, as the system's scheme is. */
const shoot = async (page: Page, name: string) => {
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme })
    await expect(page.locator('html')).toHaveAttribute('data-theme', scheme)
    await still(page)
    await page.screenshot({ path: `test-results/task-links-${name}-${scheme}.png`, scale: 'css', animations: 'disabled' })
  }
  await page.emulateMedia({ colorScheme: 'light' })
}

/** A task's id and its project's, as the profile's store keeps them. */
const idsOf = (home: string, title: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    return store.prepare('SELECT id, project_id AS project FROM tasks WHERE title = ?').get(title) as
      | { id: string; project: string }
      | undefined
  } finally {
    store.close()
  }
}

/** How many tasks and runs the store holds: what opening a link must leave as it was. */
const countsOf = (home: string) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'), { readOnly: true })
  try {
    const count = (table: string) => (store.prepare(`SELECT count(*) AS n FROM ${table}`).get() as { n: number }).n
    return { tasks: count('tasks'), runs: count('runs') }
  } finally {
    store.close()
  }
}

test('copies a task’s link, and opens the task from it, saying why where it can’t', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  const { electronApp, page } = await launch(home)
  try {
    await openFirstProject(electronApp, page, kestrel)
    await sizeWindow(electronApp, page, 1100, 720)
    await startTask(page, 'Return 409 on a reused key')
    await expect.poll(() => idsOf(home, 'Return 409 on a reused key')).toBeDefined()
    const ids = idsOf(home, 'Return 409 on a reused key')!
    const link = taskLinkOf(ids.id, ids.project)

    // Its menu has Copy link: pressing it says so at once, and the clipboard holds the link, ids only.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    await page
      .getByRole('button', { name: /Return 409 on a reused key/ })
      .first()
      .click()
    await page.getByRole('button', { name: 'More for this task' }).click()
    await expect(page.getByRole('menuitem', { name: 'Copy link' })).toBeVisible()
    await shoot(page, 'menu')
    await page.getByRole('menuitem', { name: 'Copy link' }).click()
    await expect(page.getByRole('status').filter({ hasText: 'Link copied' })).toBeVisible()
    await expect.poll(() => electronApp.evaluate(({ clipboard }) => clipboard.readText())).toBe(link)
    expect(link).toBe(`althar://task?id=${ids.id}&project=${ids.project}`)

    // Its card on the board has the same, in its corner.
    await page.getByRole('button', { name: /^Back to / }).click()
    await page.getByRole('button', { name: /^kestrel Last task/ }).click()
    const card = page.locator(`article[data-move="${ids.id}"]`).filter({ has: page.getByRole('button', { name: 'Card options' }) })
    await card.hover()
    await card.getByRole('button', { name: 'Card options' }).click()
    await expect(page.getByRole('menuitem', { name: 'Copy link' })).toBeVisible()
    await shoot(page, 'card-menu')
    await page.getByRole('menuitem', { name: 'Copy link' }).click()
    await expect(page.getByRole('status').filter({ hasText: 'Link copied' })).toBeVisible()
    await expect.poll(() => electronApp.evaluate(({ clipboard }) => clipboard.readText())).toBe(link)

    // Handed to the running app from the home, the link brings the window to the task's thread.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const before = countsOf(home)
    const menu = page.getByRole('button', { name: 'More for this task' })
    await expect(menu).toBeHidden()
    await openedAgain(electronApp, link)
    await expect(menu).toBeVisible()
    // It only opened: no task was made and no run started by it.
    expect(countsOf(home)).toEqual(before)

    // A task Althar hasn't: said over the window, with the project's board instead.
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    await openedAgain(electronApp, taskLinkOf(`task_${'0'.repeat(32)}`, ids.project))
    const gone = page.getByRole('dialog', { name: 'This task isn’t in Althar' })
    await expect(gone).toContainText('deleted')
    await expect(gone.getByRole('button', { name: 'Open the board' })).toBeVisible()
    await shoot(page, 'gone')
    await gone.getByRole('button', { name: 'Open the board' }).click()
    await expect(gone).toBeHidden()

    // A link it can't read: more than its two ids.
    await openedAgain(electronApp, `${link}&text=Fix%20it`)
    const unread = page.getByRole('dialog', { name: 'This link can’t be opened' })
    await expect(unread).toContainText('holds its task and its project, and nothing else')
    await shoot(page, 'unread')
  } finally {
    await electronApp.close()
  }
})
