import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { expect, type Page, test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch, openFirstProject } from './support'

const expectWindowsCaptionSpace = async (page: Page) => {
  if (process.platform !== 'win32') return
  await expect
    .poll(() =>
      page
        .getByRole('banner')
        .first()
        .evaluate((bar) => {
          const browser = navigator as Navigator & { windowControlsOverlay?: { getTitlebarAreaRect(): DOMRect } }
          const area = browser.windowControlsOverlay?.getTitlebarAreaRect()
          if (area === undefined || area.width === 0 || area.width >= window.innerWidth) return false
          const style = getComputedStyle(bar)
          return (
            Number.parseFloat(style.paddingLeft) >= area.left && Number.parseFloat(style.paddingRight) >= window.innerWidth - area.right
          )
        }),
    )
    .toBe(true)
}

/*
 * The least of the app that has to work on every system: it starts, shows
 * the first screen, and makes a project of a git repository. CI runs this
 * one on Windows, where nothing else of the suite runs yet.
 */

test('starts on the first screen and makes a project of a repository', async () => {
  // A space in the path, as in a Windows user's own folder.
  const home = mkdtempSync(join(tmpdir(), 'althar e2e '))
  const { electronApp, page } = await launch(home)
  try {
    // Accounts are off, as a release has them: the first run starts at the welcome's tour, with no door before it.
    await expect(page.getByRole('heading', { name: 'Work happens in projects', level: 1 })).toBeVisible()
    await expectWindowsCaptionSpace(page)
    await openFirstProject(electronApp, page, repository(home))
    await expect(page.getByRole('heading', { name: 'kestrel', level: 1 })).toBeVisible()
    await expectWindowsCaptionSpace(page)
  } finally {
    await electronApp.close()
  }
})
