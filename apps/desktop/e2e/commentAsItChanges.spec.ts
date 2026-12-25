import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { test } from '@playwright/test'

import { author, repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

/*
 * A comment half written on a changed file's lines while the agent goes on
 * changing it: the words stay, at their line where it is now, and are
 * there again on coming back from another file, or to what the task changed.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, ...author } }).trim()

const write = (root: string, path: string, text: string) => {
  mkdirSync(dirname(join(root, path)), { recursive: true })
  writeFileSync(join(root, path), text)
}

const LIMITS = 'src/refunds/limits.ts'
const WINDOW = 'src/refunds/window.ts'

test('a comment half written stays with its line as the agent changes the file, and as another is opened', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1300, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Rate-limit refunds per partner', '[lead:finish]')
    const worktree = git(repo, 'worktree', 'list', '--porcelain')
      .split('\n\n')
      .find((one) => /branch refs\/heads\/althar\/rate-limit/.test(one))
      ?.split('\n')[0]
      ?.slice('worktree '.length)
    if (worktree === undefined) throw new Error('No worktree for the task')
    const commit = (said: string) => {
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', said)
    }
    write(worktree, LIMITS, 'export const perWindow = 20\nexport const windowSeconds = 86_400\n')
    write(worktree, WINDOW, 'export const opens = 0\n')
    commit('Limit refunds per partner')
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    await page.getByRole('button', { name: `Open the diff of ${LIMITS}` }).click()
    const limits = page.getByRole('group', { name: LIMITS })
    await limits.getByRole('button', { name: 'Comment on line 2' }).click()
    await page.getByRole('textbox', { name: 'Comment on line 2' }).fill('A day is too long for')

    // Two lines above it, and one after: its line is the fourth now, and what is typed goes on where it was.
    write(
      worktree,
      LIMITS,
      '// How many refunds a partner may ask for.\n\nexport const perWindow = 20\nexport const windowSeconds = 86_400\nexport const burst = 5\n',
    )
    commit('Say what the limits are')
    await expect(limits.getByRole('button', { name: 'Comment on line 5' })).toBeVisible()
    const comment = page.getByRole('textbox', { name: 'Comment on line 4' })
    await expect(comment).toHaveValue('A day is too long for')
    await expect(comment).toBeFocused()
    await page.keyboard.type(' a partner')
    await expect(comment).toHaveValue('A day is too long for a partner')

    // Another file has none of it; back at the first, it is there.
    const file = (name: string) =>
      page.getByRole('dialog', { name: 'Changes' }).getByRole('navigation').getByRole('button').filter({ hasText: name })
    await file('window.ts').click()
    await expect(page.getByRole('group', { name: WINDOW })).toBeVisible()
    await expect(page.getByRole('textbox', { name: /^Comment on/ })).toHaveCount(0)
    await file('limits.ts').click()
    await expect(comment).toHaveValue('A day is too long for a partner')

    // Closed and opened again, it is there still.
    await page
      .getByRole('dialog', { name: 'Changes' })
      .getByRole('button', { name: /^Close/ })
      .click()
    await expect(limits).toHaveCount(0)
    await page.getByRole('button', { name: `Open the diff of ${LIMITS}` }).click()
    await expect(comment).toHaveValue('A day is too long for a partner')
  } finally {
    await app.close()
  }
})
