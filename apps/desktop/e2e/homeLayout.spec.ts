import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch } from './driver/driver'
import { expectPanes, openFirstProject, showPanes } from './driver/flows'

test('a project’s home, laid out as the board alone, is so again after another of its views', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(home))
    await showPanes(page, { conversation: false, board: true })
    const views = page.getByRole('radiogroup', { name: 'View' })
    await views.getByRole('radio', { name: /^Artifacts/ }).click()
    await views.getByRole('radio', { name: 'Tasks' }).click()
    await expectPanes(page, { conversation: false, board: true })
  } finally {
    await app.close()
  }
})
