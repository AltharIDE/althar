import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, shown, startTask } from './driver/flows'

for (const appearance of ['light', 'dark'] as const)
  test(`shows an external wait as work in progress in ${appearance}, and Stop cancels it`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    mkdirSync(join(home, 'profile'), { recursive: true })
    writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance }))
    const app = await launch(home, {}, { scheme: 'system' })
    const page = app.window
    try {
      await openFirstProject(app, repository(home))
      await startTask(page, 'Watch the deployment', '[lead:wait-for-external]')
      await expect(shown(page, /Waiting: The deployment to finish/).first()).toBeVisible()
      await page.getByRole('button', { name: /Open task/ }).click()
      await expect(page.getByRole('heading', { name: /Watch the deployment/, level: 1 })).toBeVisible()
      const header = page.getByRole('banner', { name: 'Watch the deployment' })
      await header.getByText('Waiting', { exact: true }).hover()
      await expect(page.getByRole('tooltip')).toContainText('Waiting: The deployment to finish')
      await expect(page.getByRole('tooltip')).toContainText('next check')
      await expect(page.getByRole('button', { name: 'Answer the lead' })).toHaveCount(0)
      await expect.poll(() => page.appearance()).toBe(appearance)
      await page.still()
      await page.screenshot({ path: `test-results/external-wait-${appearance}.png` })
      if (appearance === 'light') {
        await page.setSize(880, 700)
        await header.getByText('Waiting', { exact: true }).hover()
        await expect(page.getByRole('tooltip')).toContainText('next check')
        await page.still()
        await page.screenshot({ path: 'test-results/external-wait-narrow.png' })
      }
      await page.getByRole('button', { name: 'More for this task' }).click()
      await page.getByRole('menuitem', { name: /Stop the task/ }).click()
      await expect(shown(page, 'Stopped', { exact: true }).first()).toBeVisible()
      await expect(header.getByText('Waiting', { exact: true })).toHaveCount(0)
    } finally {
      await app.close()
    }
  })
