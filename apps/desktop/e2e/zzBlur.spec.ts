import { mkdirSync, mkdtempSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { film } from './driver/besideApp'
import { appKind, expect, launch } from './driver/driver'
import { launchElectron } from './driver/electron'
import { openFirstProject } from './driver/flows'
import { askForLessMotion, asksForLessMotion, leaveMotionAs } from './driver/systemMotion'

test.skip(appKind() === 'electron', 'both are filmed in the native run')

for (const which of ['native', 'electron'] as const)
  test(`Home's ideas change, filmed on the screen, ${which}`, async () => {
    test.setTimeout(240_000)
    const less = asksForLessMotion()
    askForLessMotion(false)
    const home = realpathSync.native(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
    mkdirSync(join(home, 'Desktop'))
    const app = await (which === 'native' ? launch(home) : launchElectron(home, {}, {}))
    const page = app.window
    try {
      await openFirstProject(app, repository(home))
      await page
        .getByRole('navigation', { name: 'Projects' })
        .getByRole('button', { name: /^Home/ })
        .click()
      await expect(page.getByRole('textbox', { name: /^Ask anything/ })).toBeVisible()
      await page.emulate({ reducedMotion: 'no-preference' })
      // No field is in use.
      await page.mouse.click(60, 400)
      await page.mouse.move(700, 2)
      await new Promise((done) => setTimeout(done, 18_000))
      console.log('FILM from', Date.now())
      await film(`test-results/blur-${which}`, process.platform === 'win32' ? 200 : 90)
      console.log('FILM to', Date.now())
    } finally {
      await app.close()
      leaveMotionAs(less)
    }
  })
