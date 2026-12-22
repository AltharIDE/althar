import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, showPanes, startTask } from './driver/flows'

/*
 * A change whose lead built nothing: no commits on its branch, no pull
 * request. Its card and header say Nothing built, not Ready to accept, and
 * Done settles it where it is, with no Accept and no merge. Its shots are
 * test-results/nothing-built-*.png.
 */

for (const appearance of ['light', 'dark'] as const) {
  test(`says Nothing built, not Ready to accept, on its board card and in its header, ${appearance}`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    const projects = join(home, 'Projects')
    mkdirSync(projects)
    mkdirSync(join(home, 'profile'), { recursive: true })
    writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance }))
    const app = await launch(home, {}, { scheme: 'system' })
    const page = app.window
    try {
      await openFirstProject(app, repository(projects))
      await startTask(page, 'Plan usage shows what is left on OpenCode Zen', '[lead:finish]')
      await expect(page.getByText('Ready', { exact: true })).toBeVisible()
      await showPanes(page, { conversation: true, board: true })
      const work = page.getByRole('region', { name: 'The project’s work' })
      await expect(work.getByText('Nothing built', { exact: true })).toBeVisible()
      await expect(work.getByText('Ready to accept')).toHaveCount(0)
      await page.still()
      await work
        .getByRole('article')
        .filter({ hasText: 'Nothing built' })
        .screenshot({ path: `test-results/nothing-built-card-${appearance}.png` })

      await work.getByRole('article').filter({ hasText: 'Nothing built' }).click()
      await expect(page.getByRole('heading', { name: /Plan usage shows what is left/, level: 1 })).toBeVisible()
      await expect(page.getByText('Nothing built', { exact: true }).filter({ visible: true }).first()).toBeVisible()
      await expect(page.getByText('Ready to accept').filter({ visible: true })).toHaveCount(0)
      await page.still()
      await page.screenshot({
        path: `test-results/nothing-built-header-${appearance}.png`,
        clip: { x: 0, y: 0, width: 1100, height: 110 },
      })
    } finally {
      await app.close()
    }
  })
}

test('settles it as Done from its board card, with no pull request', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home, {}, { scheme: 'system' })
  const page = app.window
  try {
    await openFirstProject(app, repository(projects))
    await startTask(page, 'Plan usage shows what is left on OpenCode Zen', '[lead:finish]')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await showPanes(page, { conversation: true, board: true })
    const work = page.getByRole('region', { name: 'The project’s work' })
    const card = work.getByRole('article').filter({ hasText: 'Nothing built' })
    await expect(card).toBeVisible()
    await expect(card.getByRole('button', { name: 'Accept' })).toHaveCount(0)
    await card.hover()
    await card.getByRole('button', { name: 'Done' }).click()
    await expect(work.getByText('Nothing built', { exact: true })).toHaveCount(0)
  } finally {
    await app.close()
  }
})
