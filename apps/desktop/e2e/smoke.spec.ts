import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * The least of the app that has to work on every system: it starts, shows
 * the first screen, and makes a project of a git repository. CI runs this
 * one on Windows, where nothing else of the suite runs yet.
 */

test('starts on the first screen and makes a project of a repository', async () => {
  // A space in the path, as in a Windows user's own folder.
  const home = mkdtempSync(join(tmpdir(), 'althar e2e '))
  const app = await launch(home)
  try {
    // Accounts are off, as a release has them: the first run starts at the welcome's tour, with no door before it.
    await expect(app.window.getByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeVisible()
    await openFirstProject(app, repository(home))
    await expect(app.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  } finally {
    await app.close()
  }
})
