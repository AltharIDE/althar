import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Loc, type Win } from './driver/driver'
import { openFirstProject, projectSettings, showPanes, backToWork, shown, planTask } from './driver/flows'

/*
 * A task that works Local, in the person's own checkout (ADR-091), in a real
 * window with the fake agent: the project starts tasks Local; a plan says so;
 * started with the person's edit not committed there, it asks first, waits as
 * answered and takes the checkout once it is committed; a second task waits
 * for it Up next; abandoned, the checkout goes back to main and the next one
 * takes it, and goes back again once that one is abandoned too. Each part is
 * shot light and dark: test-results/local-*.png.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** Photograph a complete plan held still: its real countdown can otherwise start it between the light and dark shots. */
const holdForShot = async (page: Win) => {
  await expect(page.getByRole('button', { name: 'Start now', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Hold', exact: true }).click()
  const start = page.getByRole('button', { name: 'Start', exact: true })
  await expect(start).toBeVisible()
  return start
}

/** The window at 1×, light and then dark, with `part` in it. */
const shoot = async (page: Win, part: Loc, name: string) => {
  await part.scrollIntoViewIfNeeded()
  await page.still()
  await page.screenshot({ path: `test-results/local-${name}-light.png`, animations: 'disabled' })
  await page.emulate({ colorScheme: 'dark' })
  await expect.poll(() => page.appearance()).toBe('dark')
  await page.still()
  await page.screenshot({ path: `test-results/local-${name}-dark.png`, animations: 'disabled' })
  await page.emulate({ colorScheme: 'light' })
  await expect.poll(() => page.appearance()).toBe('light')
}

/**
 * What the task's page and the checkout showed, first in a failure's message: a quarantined failure keeps no trace, only
 * the start of what it says (#569). Its header, the end of its thread, and the checkout's branch and what isn't committed.
 */
const whatItSaw = async (page: Win, root: string) => {
  const words = async (part: Loc, last: number) => {
    // Only what is there now: waiting for a part that never came would spend the failure's own time. The last one, as the
    // frames of other screens stay behind it.
    const text = (await part.count()) === 0 ? '' : ((await part.last().textContent()) ?? '')
    const flat = text.replace(/\s+/g, ' ').trim()
    return flat === '' ? '(nothing)' : flat.length > last ? `…${flat.slice(-last)}` : flat
  }
  const header = await words(page.getByRole('banner'), 200)
  const thread = await words(page.getByRole('region', { name: 'Thread' }), 500)
  // A git that can't read it says why, rather than losing what the window showed and the failure itself.
  const checkout = (() => {
    try {
      return `${git(root, 'branch', '--show-current')}, ${git(root, 'status', '--porcelain') || 'all committed'}`
    } catch (error) {
      return `unread: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`
    }
  })()
  return `It saw: header: ${header} | thread: ${thread} | checkout: ${checkout}`
}

/** Abandons the task open in the window, from its menu. */
const abandon = async (page: Win) => {
  await page.getByRole('button', { name: 'More for this task' }).click()
  await page
    .getByRole('menu')
    .getByRole('menuitem', { name: /Abandon/ })
    .click()
  await page.getByRole('dialog', { name: 'Abandon this task?' }).getByRole('button', { name: 'Abandon task' }).click()
}

test('works Local: asks before it takes the checkout, waits for it, and gives it back', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const root = repository(projects)
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, root)

    // The project starts new tasks Local.
    await projectSettings(page, 'Tasks')
    const startIn = page.getByRole('main').getByRole('radiogroup', { name: 'New tasks start in' })
    await startIn.getByRole('radio', { name: 'Local' }).click()
    await expect(startIn.getByRole('radio', { name: 'Local' })).toHaveAttribute('aria-checked', 'true')
    await shoot(page, page.getByText('Your checkout, one task at a time', { exact: true }), 'settings')
    await backToWork(page)

    // Planned, it works Local, as the project starts tasks; the person's own edit to a file git tracks isn't committed there
    // (a file it doesn't track holds nothing back, DEV-322).
    writeFileSync(join(root, 'README.md'), '# kestrel\n\nMine, not committed\n')
    await planTask(page, 'Fix the login', '[lead:wait]')
    const worksIn = page.getByRole('radiogroup', { name: 'Works in' })
    await expect(worksIn.getByRole('radio', { name: 'Local' })).toHaveAttribute('aria-checked', 'true')
    const start = await holdForShot(page)
    await shoot(page, worksIn, 'plan')
    await start.click()

    // It asks before it takes the checkout, in its thread; nothing switches under the edit.
    const work = page.getByRole('region', { name: 'The project’s work' })
    await showPanes(page, { conversation: false, board: true })
    await work.getByRole('button', { name: 'Fix the login', exact: true }).click()
    const wait = page.getByRole('button', { name: 'Wait until they’re committed' })
    // Where it doesn't come, what was there instead (#569): the cause isn't known yet.
    await expect(wait)
      .toBeVisible()
      .catch(async (error: unknown) => {
        // The report never stands in for the failure: one it can't make says so, and the failure follows all the same.
        const saw = await whatItSaw(page, root).catch((unread: unknown) => `It saw nothing it could read: ${String(unread)}`)
        throw new Error(`The ask didn't come. ${saw}\n${error instanceof Error ? error.message : String(error)}`)
      })
    await shoot(page, wait, 'ask')
    expect(git(root, 'branch', '--show-current')).toBe('main')
    await wait.click()
    await expect(shown(page, 'Waits for Local')).toBeVisible()
    await shoot(page, page.getByRole('banner').last(), 'header-waits')

    // Committed: it takes the checkout, on a branch of its own, says so, and its composer says Local.
    git(root, 'add', 'README.md')
    git(root, 'commit', '-q', '-m', 'My notes')
    const checkedOut = shown(page, /^kestrel: checked out /)
    await expect(checkedOut).toBeVisible()
    const branch = git(root, 'branch', '--show-current')
    expect(branch).not.toBe('main')
    await shoot(page, checkedOut, 'checked-out')
    const local = page.getByText('Local', { exact: true }).filter({ visible: true }).last()
    await expect(local).toBeVisible()
    await shoot(page, local, 'composer')

    // A second task waits for the checkout: its plan says for which, and Up next on the board.
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await backToWork(page)
    await planTask(page, 'Dark mode for Settings', '[lead:finish]')
    const taken = shown(page, 'Waits for Fix the login.', { exact: true })
    await expect(taken).toBeVisible()
    const startWaiting = await holdForShot(page)
    await shoot(page, taken, 'plan-taken')
    await startWaiting.click()
    await showPanes(page, { conversation: false, board: true })
    const next = work.getByRole('region', { name: 'Up next' })
    await expect(next.getByText('After Fix the login')).toBeVisible()
    await expect(next.getByText('Waits for Local', { exact: true })).toBeVisible()
    await expect(next.getByText('Paused', { exact: true })).toHaveCount(0)
    // Change is the usual kind and is no longer repeated on a board row; both tasks still name Local.
    await expect(work.getByText('Local', { exact: true })).toHaveCount(2)
    await shoot(page, work, 'board')

    // The first abandoned: the checkout goes back to main, and the second takes it.
    await work.getByText('Fix the login', { exact: true }).click()
    await abandon(page)
    await expect(shown(page, 'kestrel is back on main')).toBeVisible()
    await shoot(page, shown(page, 'kestrel is back on main'), 'back')
    await expect.poll(() => git(root, 'branch', '--show-current')).not.toBe(branch)
    await expect.poll(() => git(root, 'branch', '--show-current')).not.toBe('main')

    // The second abandoned too: back on main, with the person's commit, and nothing of theirs stashed.
    await page.getByRole('button', { name: 'Back to kestrel' }).click()
    await showPanes(page, { conversation: false, board: true })
    await work.getByText('Dark mode for Settings', { exact: true }).click()
    await abandon(page)
    await expect.poll(() => git(root, 'branch', '--show-current')).toBe('main')
    expect(git(root, 'log', '-1', '--format=%s')).toBe('My notes')
    expect(git(root, 'stash', 'list')).toBe('')
    expect(git(root, 'status', '--porcelain')).toBe('')
  } finally {
    await app.close()
  }
})
