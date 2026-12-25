import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Page, test } from '@playwright/test'
import { THREAD_LINK_FEATURE } from '@althar/contracts'

import { author, repository } from '../tests/repository'
import { launch, openFirstProject, shown, sizeWindow, startTask, still } from './support'

/*
 * A task whose repository is on a company's own GitLab that no one connected
 * (DEV-212), in a real window with the fake agent and a fake GitLab at
 * http://gitlab.fnt.test, plain http as a company's own server may be: its
 * Change card names GitLab, as asking the server found it, and leads to
 * connecting that very server, its address filled in, with a token made there;
 * its pages, plain http and all, may go to the person's browser; and once
 * connected, the merge request the person opened on its page meanwhile is the
 * task's, not a second one. The card's screenshots,
 * light and dark, go in test-results/selfHostedGitLab/ at the repository's root.
 */

const SERVER = 'http://gitlab.fnt.test'
const SHOTS = join('..', '..', 'test-results', 'selfHostedGitLab')

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, ...author } }).trim()

/** The task's worktree, by the branch Althar made for it. */
const worktreeOf = (repo: string) => {
  const block = git(repo, 'worktree', 'list', '--porcelain')
    .split('\n\n')
    .find((one) => one.includes('branch refs/heads/althar/'))
  const path = block?.split('\n')[0]?.slice('worktree '.length)
  const branch = block
    ?.split('\n')
    .find((line) => line.startsWith('branch '))
    ?.slice('branch refs/heads/'.length)
  if (path === undefined || branch === undefined) throw new Error('No task worktree')
  return { path, branch }
}

/** The card, light and then dark, at 1×. */
const shoot = async (page: Page, card: ReturnType<Page['getByRole']>, name: string) => {
  for (const scheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: scheme })
    await expect(page.locator('html')).toHaveAttribute('data-theme', scheme)
    await page.mouse.move(5, 5)
    await still(page)
    await card.screenshot({ path: join(SHOTS, `${name}${scheme === 'dark' ? '-dark' : ''}.png`), scale: 'css', animations: 'disabled' })
  }
  await page.emulateMedia({ colorScheme: 'light' })
}

test('a company’s own GitLab no one connected: the card leads to connecting it, and takes the merge request opened on its page', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home, 'engine')
  const remote = join(home, 'engine.git')
  const opened = join(home, 'opened-on-gitlab.json')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  git(repo, 'remote', 'add', 'origin', `${SERVER}/fnt/engine.git`)
  // The person's own push to origin lands where the fake GitLab's does.
  git(repo, 'config', 'remote.origin.pushurl', remote)
  git(repo, 'push', '-q', remote, 'main')
  const { electronApp, page } = await launch(home, {
    ALTHAR_FAKE_REMOTE: remote,
    ALTHAR_FAKE_GITLAB: SERVER,
    ALTHAR_FAKE_GITLAB_OPENED: opened,
  })
  try {
    await sizeWindow(electronApp, page, 1500, 900)
    // Nothing goes to the person's real browser: what would is kept to look at.
    await electronApp.evaluate(({ shell }) => {
      const sent: Array<string> = []
      ;(globalThis as unknown as { sent: Array<string> }).sent = sent
      shell.openExternal = async (url: string) => void sent.push(url)
    })
    await openFirstProject(electronApp, page, repo)
    await expect(page.getByRole('heading', { name: 'engine', level: 1 })).toBeVisible()

    // Its lead commits, and the person stops it there: its work ends on its branch, nothing at work on it.
    await startTask(page, 'Prompt debugging', '[lead:wait]')
    await page.getByRole('button', { name: /Open task/ }).click()
    await expect(shown(page, 'Implementing', { exact: true }).first()).toBeVisible()
    const work = worktreeOf(repo)
    writeFileSync(join(work.path, 'debug.py'), 'def debug():\n    return True\n')
    git(work.path, 'add', '.')
    git(work.path, 'commit', '-q', '-m', 'Debug prompts')
    await page.getByRole('button', { name: 'Interrupt the lead' }).click()
    await expect(shown(page, 'Stopped', { exact: true })).toBeVisible()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()

    // Looked at, the server its remote names is asked what it is: GitLab, which connecting leads to, with what it gives.
    const card = page.getByRole('article', { name: 'Prompt debugging' })
    await expect(card.getByRole('button', { name: 'Connect GitLab' })).toBeVisible()
    await expect(card.getByText('Althar opens and follows its merge request once GitLab is connected.')).toBeVisible()
    await expect(card.getByText(/No code host/)).toHaveCount(0)
    await shoot(page, card, 'unconnected')

    // Its page over plain http goes to the person's browser as the card opens it, a code host's page worked out from the
    // remote (openHostPage); the window's other links keep the narrower rule, which refuses plain http to the web.
    const pageAt = `${SERVER}/fnt/engine/-/merge_requests/new`
    await page.evaluate((url) => void window.open(url, '_blank'), pageAt)
    await page.evaluate(([url, feature]) => void window.open(url, '_blank', feature), [pageAt, THREAD_LINK_FEATURE] as const)
    await expect.poll(() => electronApp.evaluate(() => (globalThis as unknown as { sent: Array<string> }).sent)).toEqual([pageAt])

    // The person pushes its branch with their own git, and opens its merge request on GitLab's own page.
    git(work.path, 'push', '-q', remote, work.branch)
    writeFileSync(opened, JSON.stringify({ title: 'Prompt debugging', source: work.branch, headSha: git(work.path, 'rev-parse', 'HEAD') }))

    // Connecting it: that server's walk in, beside the card, its address filled in, a token made there with the api scope.
    await card.getByRole('button', { name: 'Connect GitLab' }).click()
    const panel = page.getByRole('complementary', { name: 'Connect GitLab' })
    await expect(panel.getByLabel('Server address')).toHaveValue(SERVER)
    await expect(panel.getByText('GitLab answers at gitlab.fnt.test', { exact: false })).toBeVisible()
    await panel.getByRole('button', { name: 'Make a token' }).click()
    await expect(panel.getByText(/single sign-on/)).toBeVisible()
    await expect(panel.getByText('Opens with the api scope ticked.')).toBeVisible()
    // Its token page, on that server over plain http, goes to the person's browser.
    await panel.getByRole('button', { name: /token page$/ }).click()
    await expect
      .poll(() => electronApp.evaluate(() => (globalThis as unknown as { sent: Array<string> }).sent))
      .toEqual([pageAt, expect.stringMatching(/^http:\/\/gitlab\.fnt\.test\/-\/user_settings\/personal_access_tokens\?/)])
    await panel.getByRole('button', { name: 'Paste it myself' }).click()
    await panel.getByLabel('Paste it').fill('glpat-e2e')
    await panel.getByRole('button', { name: 'Check' }).click()
    await expect(panel.getByRole('heading', { name: 'Connected as you' })).toBeVisible()
    await panel.getByRole('button', { name: 'Done' }).click()
    await expect(panel).toHaveCount(0)

    // Connected, the merge request opened on GitLab's page is the task's: the card follows it, and opens no second one.
    const change = page.getByRole('article', { name: 'Prompt debugging' })
    await expect(change.getByText('MR !1')).toBeVisible()
    await expect(change.getByRole('button', { name: 'Connect GitLab' })).toHaveCount(0)
    await expect(change.getByRole('button', { name: 'Open a draft pull request' })).toHaveCount(0)
    await shoot(page, change, 'attached')
  } finally {
    await electronApp.close()
  }
})
