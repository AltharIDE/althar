import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject, startTask, toConversation } from './driver/flows'
import { coloursOf, contrastOf } from './driver/hooks'
import { askForContrast, systemColours } from './driver/systemContrast'

/*
 * A person's contrast theme, which Windows has: everything is in its colours, as Chromium puts a page in them by itself, and as
 * they were once it is off.
 */

const homeOf = () => {
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  mkdirSync(join(home, 'Projects'))
  return home
}

test('a contrast theme gives every screen its colours, and gives them back', async () => {
  test.skip(appKind() === 'electron', 'Chromium puts its pages in them by itself')
  const home = homeOf()
  const app = await launch(home)
  const page = app.window
  try {
    await openFirstProject(app, repository(join(home, 'Projects')))
    await startTask(page, 'Fix the refunds page')
    await expect(page.getByText('Ready', { exact: true })).toBeVisible()
    await page.still()
    const before = await coloursOf(app)
    // Windows 11's Night sky.
    await contrastOf(app, ['#000000', '#ffffff', '#8080ff', '#a6a6a6', '#d6b4fd', '#2b2b2b'])
    expect(await coloursOf(app)).toMatchObject({ behind: '#000000', text: '#ffffff' })
    await page.still()
    await page.screenshot({ path: 'test-results/contrast-board.png' })
    await page.getByRole('button', { name: /Open task/ }).click()
    await toConversation(page)
    await page.still()
    await page.screenshot({ path: 'test-results/contrast-task.png' })
    // And its Desert, a light one.
    await contrastOf(app, ['#fffaef', '#3d3d3d', '#1c5e75', '#676767', '#903909', '#fff5e3'])
    await page.still()
    await page.screenshot({ path: 'test-results/contrast-task-light.png' })
    await contrastOf(app)
    expect(await coloursOf(app)).toEqual(before)
  } finally {
    await app.close()
  }
})

test('Windows’ own contrast theme is heard as the person turns it on, and off', async () => {
  test.skip(process.platform !== 'win32' || appKind() === 'electron', 'only Windows has one, and Chromium hears it by itself')
  test.skip(process.env.CI !== 'true', 'it turns the whole computer’s own setting')
  const home = homeOf()
  const { on: was } = systemColours()
  try {
    askForContrast(false)
    const app = await launch(home)
    try {
      await openFirstProject(app, repository(join(home, 'Projects')))
      const before = await coloursOf(app)
      askForContrast(true)
      // The rest of a theme comes after its first word, so the system is asked each time.
      await expect
        .poll(async () => {
          const [{ on, behind, text }, drawn] = [systemColours(), await coloursOf(app)]
          return on && drawn.behind === behind && drawn.text === text
        })
        .toBe(true)
      askForContrast(false)
      await expect.poll(async () => (await coloursOf(app)).behind).toBe(before.behind)
    } finally {
      await app.close()
    }
  } finally {
    askForContrast(was)
  }
})
