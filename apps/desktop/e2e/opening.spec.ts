import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'

/*
 * How a window opens, in the real app: under Althar's light and mark where
 * there is no project yet, and where there is something to come back to, with
 * the mark a moment, over a window that can be used. The native app plays it in
 * a spec only where it is asked to (`ALTHAR_LAUNCH`); Electron always does.
 */

test('a window opens onto the first screen, and with a project onto the home, which takes a press at once', async () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const projects = join(home, 'Projects')
  mkdirSync(projects)
  const first = await launch(home, { ALTHAR_LAUNCH: 'play' })
  try {
    // The light and the mark, then what is behind them, which is used as any page is.
    await first.window.still()
    const title = first.window.getByRole('heading', { name: 'Work happens in projects' })
    await expect(title).toBeVisible()
    await first.window.getByRole('button', { name: 'Next', exact: true }).click()
    await expect(title).toHaveCount(0)
    await first.window.getByRole('button', { name: 'Skip', exact: true }).click()
    await openFirstProject(first, repository(projects, 'kestrel'))
  } finally {
    await first.close()
  }

  const again = await launch(home, { ALTHAR_LAUNCH: 'play' })
  try {
    const tabs = again.window.getByRole('navigation', { name: 'Projects' })
    await tabs.getByRole('button', { name: /^kestrel/ }).click()
    await expect(again.window.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
  } finally {
    await again.close()
  }
})
