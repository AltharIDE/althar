import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'
import sharp from 'sharp'

import { repository } from '../tests/repository'
import { isInFront, popUps, pressOnScreen } from './driver/besideApp'
import { appKind, expect, launch } from './driver/driver'
import { onScreen, openFolder, pictureScreen } from './driver/fileManager'
import { openFirstProject } from './driver/flows'
import { mayChange, screenIs, setScreen, SMALL_SCREEN } from './driver/thisComputer'

/*
 * The island stands in the notch of a Mac that has one: its window at the very top of the screen, over the menu bar, which AppKit
 * keeps a window with a title under each time it is put in front (`constrainFrameRect:toScreen:`). A runner's screen has no notch,
 * so the app is told of one there; where its window is, the window server says.
 */

test.skip(
  process.platform !== 'darwin' || appKind() === 'electron' || process.env.ALTHAR_E2E_FOREGROUND === undefined || !mayChange(),
  'the native app’s island, on a Mac where no one is at the screen, whose size it changes',
)

/** The notch of a 14-inch MacBook Pro, in points. */
const NOTCH = { width: 185, height: 32 }

/** The screen's top row in the picture at `path`: at the notch's middle, and beside the island, with the menu bar's row under that. */
const topRow = async (path: string) => {
  const { data, info } = await sharp(path).removeAlpha().raw().toBuffer({ resolveWithObject: true })
  const dots = info.width / screenIs()[0]
  const at = (x: number, y: number) => [...data.subarray((y * info.width + Math.round(x)) * 3).subarray(0, 3)]
  const beside = info.width / 2 - 250 * dots
  return { notch: at(info.width / 2, 0), beside: at(beside, 0), bar: at(beside, 1) }
}

test('the island is in the notch: as it opens, each time it shows again, and on a screen of another size', async () => {
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), 'althar-e2e-')))
  for (const folder of ['Desktop', 'Refund notes']) mkdirSync(join(home, folder))
  writeFileSync(join(home, 'Refund notes', 'refunds.log'), 'error: refund timed out after 30 s\n')
  const was = screenIs()
  const app = await launch(home, { ALTHAR_FAKE_NOTCH: `${NOTCH.width}x${NOTCH.height}` })
  /** Its window on a screen `width` points wide: 600 by 640, centred, from the top. */
  const inNotch = (width: number) => [[(width - 600) / 2, 0, 600, 640]]
  try {
    await openFirstProject(app, repository(home))
    // While Althar is in front the island steps aside.
    const { empty } = openFolder(app, join(home, 'Refund notes'), 'refunds.log')
    for (const time of [1, 2]) {
      await pressOnScreen(empty)
      await expect.poll(() => isInFront(app)).toBe(false)
      await expect.poll(() => popUps(app)).toEqual(inNotch(was[0]))
      const picture = `test-results/island-${time}.png`
      pictureScreen(picture)
      // Nothing of a window of its own shows round what it draws, as the light line along the top of one with a title.
      const { notch, beside, bar } = await topRow(picture)
      expect(notch).toEqual([0, 0, 0])
      expect(beside).toEqual(bar)
      await pressOnScreen(onScreen(app, [700, 20]))
      await expect.poll(() => popUps(app)).toEqual([])
    }
    await pressOnScreen(empty)
    await expect.poll(() => popUps(app)).toEqual(inNotch(was[0]))
    setScreen(SMALL_SCREEN)
    await expect.poll(() => popUps(app)).toEqual(inNotch(SMALL_SCREEN[0]))
    pictureScreen('test-results/island-small.png')
  } finally {
    setScreen(was)
    await app.close()
  }
})
