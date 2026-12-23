import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { backToWork, connectGitHub, openFirstProject, projectSettings } from './driver/flows'

/*
 * A project whose repository is a fork: its clone has the repository it was
 * forked from beside its own. Once GitHub says the person can push there, the
 * project's conversation offers, over its composer, to send its tasks'
 * branches there; accepted, the offer goes and the project's settings say so.
 */

const git = (cwd: string, ...args: ReadonlyArray<string>) => execFileSync('git', args, { cwd })

test('a fork whose person can push to the repository it forks is offered it over the composer, once', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const kestrel = repository(home, 'kestrel')
  git(kestrel, 'remote', 'add', 'origin', 'https://github.test/kestrel/web.git')
  git(kestrel, 'remote', 'add', 'upstream', 'https://github.test/kestrel/api.git')
  const app = await launch(home, { ALTHAR_FAKE_REMOTE_WEB: join(home, 'remotes', 'web.git') })
  const page = app.window
  try {
    await openFirstProject(app, kestrel)
    const offer = page.getByRole('button', { name: 'Push there', exact: true })
    // Not signed in there, GitHub hasn't said the person can.
    await expect(offer).toHaveCount(0)
    await connectGitHub(page)
    await expect(offer).toBeVisible()
    await page.still()
    await page.screenshot({ path: 'test-results/fork-offer-01.png' })
    await offer.click()
    await expect(offer).toHaveCount(0)
    await projectSettings(page, 'Code and issues')
    await expect(page.getByText('kestrel/api').first()).toBeVisible()
    await backToWork(page)
    await expect(offer).toHaveCount(0)
  } finally {
    await app.close()
  }
})
