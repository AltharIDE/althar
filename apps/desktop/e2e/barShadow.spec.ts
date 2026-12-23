import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'
import sharp from 'sharp'

import { repository } from '../tests/repository'
import { expect, launch, type Win } from './driver/driver'
import { openFirstProject, say } from './driver/flows'

/*
 * The conversation bar's shade: none while the thread sits at its top, with nothing under the bar, and once it has
 * scrolled, what passes under the bar fades into it, in light and dark. Read off the pictures, which are the evidence
 * (test-results/bar-shadow-*.png).
 */

/** Right of the bar's own buttons, in the conversation: the band under the bar, and one below it, where nothing is shaded. */
const UNDER = { left: 190, top: 112, width: 320, height: 16 }
const BELOW = { left: 190, top: 160, width: 320, height: 60 }

/** How strongly what is written in a part of a picture stands off its paper, the picture's bottom left: 0 where nothing is. */
const ink = async (path: string, part: typeof UNDER) => {
  const light = async (of: typeof UNDER) => [...(await sharp(path).extract(of).greyscale().raw().toBuffer())]
  const [paper = 0] = await light({ left: 4, top: 200, width: 1, height: 1 })
  return Math.max(...(await light(part)).map((one) => Math.abs(one - paper)))
}

const shoot = async (window: Win, name: string) => {
  const path = `test-results/bar-shadow-${name}.png`
  await window.still()
  await window.screenshot({ path })
  return { under: await ink(path, UNDER), below: await ink(path, BELOW) }
}

for (const appearance of ['light', 'dark'] as const) {
  test(`the conversation bar shades the thread scrolled under it (${appearance})`, async () => {
    const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
    const projects = join(home, 'Projects')
    mkdirSync(projects)
    mkdirSync(join(home, 'profile'), { recursive: true })
    writeFileSync(join(home, 'profile', 'desktop.json'), JSON.stringify({ appearance }))
    const app = await launch(home, {}, { scheme: 'system' })
    const { window } = app
    try {
      await window.setSize(1100, 640)
      await openFirstProject(app, repository(projects))
      for (const n of [1, 2, 3, 4]) await say(window, `Question ${n}: what does the checkout retry do?`)
      await expect(window.getByRole('article', { name: 'Coordinator' }).filter({ hasText: 'Question 4:' })).toBeVisible()
      await window.mouse.move(300, 300)

      // At its top nothing is under the bar.
      await expect
        .poll(async () => {
          await window.mouse.wheel(0, -100_000)
          return (await shoot(window, `${appearance}-unscrolled`)).under
        })
        .toBeLessThan(4)

      // Scrolled, what passes there is written fainter than what is clear of it: looked at every few pixels, for longer
      // than the room between two turns or a name and its words, so some of it is written whatever stands there first.
      const passing: Array<{ readonly under: number; readonly below: number }> = []
      await window.mouse.wheel(0, 120)
      for (let step = 0; step < 14; step++) {
        await window.mouse.wheel(0, 5)
        passing.push(await shoot(window, `${appearance}-scrolled`))
      }
      const under = Math.max(...passing.map((one) => one.under))
      const below = Math.max(...passing.map((one) => one.below))
      expect(under).toBeGreaterThan(8)
      expect(under).toBeLessThan(below * 0.75)
    } finally {
      await app.close()
    }
  })
}
