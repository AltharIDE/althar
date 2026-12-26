import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject, projectSettings } from './driver/flows'

test('a field stays open for the next line', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const app = await launch(home)
  const page = app.window
  let shut = 0
  try {
    await openFirstProject(app, repository(projects))
    await projectSettings(page, 'Running')
    await page
      .getByRole('list', { name: 'Setup and teardown' })
      .getByRole('button', { name: /^kestrel/ })
      .click()
    const files = page.getByRole('region', { name: 'Copied in from your checkout' })
    const file = files.getByRole('textbox', { name: 'Add a file' })
    for (let n = 0; n < 40; n++) {
      if ((await file.count()) === 0) await files.getByRole('button', { name: 'Add a file' }).click()
      await file.fill(`.env${n}`)
      await file.press('Enter')
      const from = Date.now()
      const seen: Array<string> = []
      while (Date.now() - from < 1500) {
        const now = (await file.count()) === 0 ? 'shut' : 'open'
        if (seen.at(-1)?.split(' ')[0] !== now) seen.push(`${now} ${Date.now() - from}`)
      }
      if (seen.at(-1)?.startsWith('shut')) shut++
      console.log('FIELD', n, seen.join(' | '))
    }
    console.log('FIELD shut', shut)
    expect(shut).toBe(0)
  } finally {
    await app.close()
  }
})
