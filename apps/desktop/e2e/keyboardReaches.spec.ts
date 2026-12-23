import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, startTask } from './driver/flows'

// A question's choice has the keys as it opens, and keeps them: a letter there isn't the task's.
test('a letter pressed on a question’s choice leaves the task as it shows', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await startTask(page, 'Cache the rates', '[lead:ask] [lead:commit] [lead:finish]')
    await page.getByRole('navigation', { name: 'Projects' }).getByRole('button', { name: /^Home/ }).click()
    const asked = page.getByRole('region', { name: 'Needs you' }).getByRole('article', { name: 'Which database should the cache use?' })
    await asked.getByRole('button', { name: 'Answer' }).click()
    await expect(page.getByRole('radio', { name: 'Postgres' })).toBeFocused()
    await page.keyboard.press('o')
    await page.keyboard.press('2')
    await expect(page.getByRole('radio', { name: 'SQLite' })).toBeChecked()
    await expect(page.getByRole('radio', { name: /^Conversation/ })).toBeChecked()
  } finally {
    await app.close()
  }
})

test('the Run list opens a terminal', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const repo = repository(home)
  writeFileSync(join(repo, 'package.json'), JSON.stringify({ name: 'kestrel', private: true, scripts: { dev: 'node serve.cjs' } }))
  execFileSync('git', ['add', '.'], { cwd: repo })
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=t@althar.test', 'commit', '-q', '-m', 'Something to run'], { cwd: repo })
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repo)
    await page.getByRole('button', { name: 'Run', exact: true }).click()
    await page.getByRole('dialog', { name: 'What it runs' }).getByRole('button', { name: 'Open a terminal' }).click()
    await expect(page.getByRole('button', { name: 'Lower' })).toBeVisible()
  } finally {
    await app.close()
  }
})
