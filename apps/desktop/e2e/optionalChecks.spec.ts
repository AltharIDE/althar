import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { connectGitHub, openFirstProject, say, showPanes, toConversation } from './driver/flows'

/*
 * An optional check's failure holds nothing back (#1117), in a real window with the fake agent and the fake GitHub
 * (ADR-022): main requires `test`, which passes; Cloudflare's preview build, which it doesn't require, fails. The task's
 * card reads Ready to accept, with no red, and says the optional failure quietly. The screenshot is this change's evidence
 * (test-results/optional-checks-card.png).
 */

test('a pull request whose only failure is an optional check reads as ready to accept, its failure a quiet note', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
  const app = await launch(home, {
    ALTHAR_FAKE_REMOTE: remote,
    ALTHAR_FAKE_CHECKS: JSON.stringify([
      { name: 'test', state: 'passed' },
      { name: 'Workers Builds: althar-site', state: 'failed' },
    ]),
    ALTHAR_FAKE_RULES: JSON.stringify({ requiredChecks: ['test'], needs: [] }),
  })
  const page = app.window
  const title = 'Althar stays light on memory with nothing running'
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await connectGitHub(page)

    await say(page, `${title}. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]`)
    await page.getByRole('button', { name: 'Start now' }).click()
    await expect(page.getByText('PR #1')).toBeVisible()

    await showPanes(page, { conversation: false, board: true })
    const card = page.getByRole('article').filter({ hasText: title })
    await expect(card.getByText('Optional Workers Builds: althar-site failed')).toBeVisible()
    await expect(card.getByText('Ready to accept')).toBeVisible()
    await expect(card.getByText('Not ready to accept')).toHaveCount(0)
    await expect(card.getByText('1 required check passed')).toBeVisible()
    await page.mouse.move(1400, 300)
    await card.screenshot({ path: 'test-results/optional-checks-card.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})

test('checks that passed are one quiet line of the task’s conversation, its pull request a link in it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  execFileSync('git', ['push', '-q', remote, 'main'], { cwd: repo })
  const app = await launch(home, { ALTHAR_FAKE_REMOTE: remote, ALTHAR_FAKE_CHECKS: JSON.stringify([{ name: 'test', state: 'passed' }]) })
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await connectGitHub(page)
    await say(page, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
    await page.getByRole('button', { name: 'Start now' }).click()
    await expect(page.getByText('PR #1')).toBeVisible()
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await app.catchOutside()
    await page.getByRole('link', { name: '#1', exact: true }).click()
    await expect.poll(() => app.outside()).toEqual(['https://github.test/kestrel/api/pull/1'])
  } finally {
    await app.close()
  }
})
