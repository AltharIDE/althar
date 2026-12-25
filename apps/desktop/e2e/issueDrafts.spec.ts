import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { connectGitHub, openFirstProject, projectSettings, say, startTask } from './driver/flows'

/*
 * Issues, from a project's settings and its tasks: where to connect a tracker,
 * beside the code hosts; and those a task's lead drafts, which wait as cards in its thread; several waiting are
 * filed in one press, under them. Its shots are test-results/issue-drafts-*.png.
 */

test('the issues a lead drafted are filed in one press', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  execFileSync('git', ['remote', 'add', 'origin', 'https://github.test/kestrel/api.git'], { cwd: repo })
  const app = await launch(home, { ALTHAR_FAKE_REMOTE: remote })
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await connectGitHub(page)
    await startTask(page, 'Look over the checkout', '[lead:finish]')
    await page
      .getByRole('button', { name: /Open task/ })
      .last()
      .click()
    await expect(page.getByText(/the task is ready for the person/)).toBeVisible()
    for (const title of ['Say why a refund failed', 'Retry the checkout twice'])
      await say(
        page,
        `Track this. [lead:call draft_issue ${JSON.stringify({ title, tracker: 'GitHub', container: 'kestrel/api', description: 'Seen on the way.' })}]`,
      )
    const all = page.getByRole('button', { name: 'File all 2' })
    await expect(all).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/issue-drafts-waiting.png', animations: 'disabled' })
    await all.click()
    await expect(all).toHaveCount(0)
    await expect(page.getByRole('link', { name: /^#1 / })).toBeVisible()
    await expect(page.getByRole('link', { name: /^#2 / })).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/issue-drafts-filed.png', animations: 'disabled' })
  } finally {
    await app.close()
  }
})

test('connecting a tracker shows the code hosts beside the trackers, and comes back to them from one', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home, { ALTHAR_FAKE_CONNECTORS: 'demo' })
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await projectSettings(page, 'Code and issues')
    await page.getByRole('button', { name: 'Connect a tracker' }).click()
    const dialog = page.getByRole('dialog')
    const hosts = dialog.getByRole('region', { name: 'Code hosts' })
    const trackers = dialog.getByRole('region', { name: 'Trackers' })
    await expect(hosts.getByText('Pull requests, their checks and review comments')).toBeVisible()
    await expect(hosts.getByText('GitHub', { exact: true })).toBeVisible()
    await expect(trackers.getByText('Issues become tasks, and tasks move their issues')).toBeVisible()
    const linear = trackers.getByRole('listitem').filter({ hasText: 'Linear' })
    const [left, right] = await Promise.all([hosts.boundingBox(), trackers.boundingBox()])
    expect((left?.x ?? 0) + (left?.width ?? 0)).toBeLessThanOrEqual(right?.x ?? 0)
    await page.still()
    await page.screenshot({ path: 'test-results/issue-drafts-connect.png', animations: 'disabled' })
    await linear.getByRole('button', { name: 'Connect' }).click()
    await expect(hosts).toHaveCount(0)
    // Linear has one way in here, so its walk opens on that way's first step.
    await dialog.getByRole('button', { name: 'Back', exact: true }).click()
    await expect(hosts).toBeVisible()
  } finally {
    await app.close()
  }
})
