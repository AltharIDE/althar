import { execFileSync } from 'node:child_process'
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

/*
 * A push its remote refuses, in a real window with the fake agent: the
 * branch's card says so with the remote's reason, and keeps all git said
 * behind Details, opened and closed there.
 */

/** What the remote says, which the sentence passes on, and what git says around it, which it doesn't. */
const SAID = 'kestrel takes no pushes on a Friday'
const GIT_SAID = 'failed to push some refs'

test('says a push failed on its card, with what git said behind Details', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  const remote = join(home, 'api.git')
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', remote])
  execFileSync('git', ['remote', 'add', 'origin', remote], { cwd: repo })
  execFileSync('git', ['push', '-q', '-u', 'origin', 'main'], { cwd: repo })
  const hook = join(remote, 'hooks', 'pre-receive')
  writeFileSync(hook, `#!/bin/sh\necho "${SAID}" >&2\nexit 1\n`)
  chmodSync(hook, 0o755)
  const app = await launch(home)
  const page = app.window
  try {
    await page.setSize(1440, 900)
    await openFirstProject(app, repo)
    await startTask(page, 'Rate-limit refunds per partner', '[lead:finish] [lead:edit]')
    await page.getByRole('button', { name: /Open task/ }).click()
    await page
      .getByRole('radiogroup', { name: 'Face' })
      .getByRole('radio', { name: /Outputs/ })
      .click()

    const push = page.getByRole('button', { name: 'Push to origin' })
    await push.click()
    const alert = page.getByRole('alert').filter({ hasText: `refused the push: ${SAID}.` })
    await expect(alert).toBeVisible()
    await expect(push).toBeEnabled()
    // git's own words stay out of the sentence until asked for.
    await expect(alert).not.toContainText(GIT_SAID)
    await expect(alert.getByRole('button', { name: 'Try again' })).toHaveCount(0)
    await alert.getByRole('button', { name: 'Details' }).click()
    await expect(alert).toContainText(GIT_SAID)
    await page.screenshot({ path: 'test-results/push-fails.png', animations: 'disabled' })
    await alert.getByRole('button', { name: 'Hide details' }).click()
    await expect(alert).not.toContainText(GIT_SAID)
  } finally {
    await app.close()
  }
})
