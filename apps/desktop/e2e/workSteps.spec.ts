import { execFileSync } from 'node:child_process'
import { appendFileSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { connectGitHub, openFirstProject, say, startTask, toConversation } from './driver/flows'
import { worktreeOf } from './support'

/*
 * What happens to a task's work is a row of its thread, with what can be done
 * about it there: a helper's opens in place to what it did (ADR-087), a change
 * its lead split is kept together with the rest, one its git made is dropped,
 * and one shipped and merged says so. Its shots are test-results/work-steps-*.png.
 */

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', ['-c', 'user.name=Lead', '-c', 'user.email=lead@althar.test', ...args], { cwd, encoding: 'utf8' }).trim()

const shoot = async (page: Win, name: string) => {
  await page.still()
  await page.screenshot({ path: `test-results/work-steps-${name}.png`, animations: 'disabled' })
}

test('a helper’s row opens in its lead’s thread to what it did, and folds again', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const turns = join(home, 'turns.json')
  const app = await launch(home, { ALTHAR_FAKE_AGENT_SCRIPT: turns })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await startTask(page, 'Fix the refunds banner', '[lead:finish]')
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    // Its first turn done: the script is for the ones after it.
    await expect(page.getByText(/the task is ready for the person/)).toBeVisible()
    const brief = { name: 'Read the banner', brief: 'Say what the banner is made of.' }
    writeFileSync(
      turns,
      JSON.stringify({
        lead: [[{ call: 'start_helper', input: brief }, { say: 'A helper reads it.' }], [{ say: 'The helper is back.' }]],
        helper: [[{ uses: 'Read banner.tsx' }, { say: 'It is one heading and a link.' }]],
      }),
    )
    await say(page, 'Have a helper read the banner.')
    await page.getByRole('button', { name: 'See its work' }).click()
    const work = page.getByRole('list', { name: 'Its work' })
    await expect(work.getByRole('listitem').filter({ hasText: 'It is one heading and a link.' })).toBeVisible()
    await expect(work.getByRole('listitem').filter({ hasText: 'Ran Read banner.tsx' })).toBeVisible()
    await shoot(page, 'helper')
    await page.getByRole('button', { name: 'Hide its work' }).click()
    await expect(work).toHaveCount(0)
  } finally {
    await app.close()
  }
})

test('a change its lead split is kept together, one its git made is dropped, and one shipped and merged says so', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
  const app = await launch(home, {
    ALTHAR_FAKE_REMOTE: remote,
    ALTHAR_FAKE_CHECKS: JSON.stringify([{ name: 'test', state: 'passed' }]),
  })
  const page = app.window
  const call = (tool: string, args: Record<string, unknown>) =>
    `[lead:call ${tool} ${JSON.stringify({ ...args, why: 'the person asked' })}]`
  try {
    await page.setSize(1200, 800)
    await openFirstProject(app, repo)
    await connectGitHub(page)
    await say(page, 'Raise the lanes. [coordinator:plan-no-review] [coordinator:plan-branch] [coordinator:plan] [lead:finish] [lead:edit]')
    await page.getByRole('button', { name: 'Start now' }).last().click()
    await expect(page.getByRole('article', { name: 'Raise the lanes' }).getByText('Ready', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)

    // Split by its lead, and the person wants one: kept together, and nothing more to do about it.
    await say(page, `Do the heights apart. ${call('start_change', { name: 'Lane heights' })}`)
    const together = page.getByRole('button', { name: 'Keep them together' })
    await expect(together).toBeVisible()
    await shoot(page, 'split')
    await together.click()
    await expect(page.getByText('Kept together', { exact: true })).toBeVisible()
    await expect(together).toHaveCount(0)

    // Its lead's git goes to a branch of its own: a change nobody asked for, dropped, its branch kept.
    const at = worktreeOf(home, 'raise-the-lanes', 'kestrel')
    git(at, 'switch', '-q', '-c', 'spike')
    await say(page, 'Where does it stand?')
    const drop = page.getByRole('button', { name: 'Drop it' })
    await expect(drop).toBeVisible()
    await shoot(page, 'git')
    await drop.click()
    await expect(page.getByText('Dropped', { exact: true })).toBeVisible()
    await expect(drop).toHaveCount(0)
    expect(git(repo, 'branch', '--list', 'spike')).toContain('spike')

    // Two changes that ship: said in the thread's quiet line, which opens to which change it was.
    await say(page, `Do the docs apart. ${call('start_change', { name: 'Lane docs', branch: 'lane-docs' })}`)
    await expect(together).toBeVisible()
    await expect.poll(() => git(repo, 'worktree', 'list', '--porcelain')).toContain('refs/heads/lane-docs')
    const docs = git(repo, 'worktree', 'list', '--porcelain')
      .split('\n\n')
      .find((one) => one.includes('refs/heads/lane-docs'))
    const folder = /^worktree (.+)$/m.exec(docs ?? '')?.[1] ?? ''
    appendFileSync(join(folder, 'lanes.md'), 'How tall a lane is.\n')
    git(folder, 'add', '-A')
    git(folder, 'commit', '-q', '-m', 'Say how tall a lane is')
    await say(page, `End in a pull request. ${call('change_part', { part: 'ending', end: 'ready' })}`)
    await say(page, `Ship the docs. ${call('ship_task', { change: 'Lane docs' })}`)
    const shipped = page.getByRole('button', { name: 'Shipped to #1' })
    await expect(shipped).toBeVisible()
    await expect(together).toHaveCount(0)
    await shipped.click()
    await expect(page.getByText('Shipped · Lane docs to PR #1.')).toBeVisible()
    await shoot(page, 'shipped')

    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()
    await page.getByRole('button', { name: /^Accept and merge/ }).click()
    await toConversation(page)
    await page.getByRole('button', { name: 'Merged #1 and Lane docs' }).click()
    await expect(page.getByRole('button', { name: /^Merged Lane docs/ })).toBeVisible()
    await shoot(page, 'merged')
  } finally {
    await app.close()
  }
})
