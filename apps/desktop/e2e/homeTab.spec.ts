import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

test('keeps Home dismissed across a restart and can reopen it', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  let app = await launch(home)
  try {
    await openFirstProject(app, repo)
    const nav = app.window.getByRole('navigation', { name: 'Projects' })
    await nav.getByRole('button', { name: 'Close Home' }).click()
    await expect(nav.getByRole('button', { name: 'Close Home' })).toHaveCount(0)
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await app.close()
    app = await launch(home)
    const reopened = app.window.getByRole('navigation', { name: 'Projects' })
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await expect(reopened.getByRole('button', { name: 'Close Home' })).toHaveCount(0)
    await reopened.screenshot({ path: 'test-results/home-dismissed.png' })
    await reopened.getByRole('button', { name: /^Home/ }).click()
    await expect(reopened.getByRole('button', { name: 'Close Home' })).toBeVisible()
    await reopened.screenshot({ path: 'test-results/home-reopened.png' })
  } finally {
    await app.close()
  }
})
