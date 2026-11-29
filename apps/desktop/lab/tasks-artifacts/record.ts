// Records the marks coming and going, as GIFs, into lab/tasks-artifacts/shots (the lab running on 6241; needs ffmpeg):
// node lab/tasks-artifacts/record.ts. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readdirSync, renameSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { chromium, type Page } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const LAB = 'http://localhost:6241/'

interface Take {
  readonly name: string
  readonly query: string
  /** What part of the window, x, y, width, height. */
  readonly crop: readonly [number, number, number, number]
  readonly act: (page: Page) => Promise<void>
}

const room = (page: Page, name: string) => page.getByRole('radio', { name: new RegExp(`^${name}`) }).click()

const TAKES: ReadonlyArray<Take> = [
  {
    // Drawing (cobalt), then it lands (violet), you go to Artifacts (it goes), and back to Tasks (it comes, as you haven't opened it).
    name: 'morph-segment',
    query: 'm=4',
    crop: [660, 46, 440, 42],
    act: async (page) => {
      await page.waitForTimeout(1200)
      await page.keyboard.press('2')
      await page.waitForTimeout(1500)
      await room(page, 'Artifacts')
      await page.waitForTimeout(1500)
      await room(page, 'Tasks')
      await page.waitForTimeout(1500)
    },
  },
  {
    // Three new; open the screenshots, come back: its "v2 new" morphs back to its versions, the others stay.
    name: 'morph-card',
    query: 'm=3&w=artifacts',
    crop: [30, 230, 620, 300],
    act: async (page) => {
      await page.waitForTimeout(1200)
      await page.getByRole('button', { name: 'App Store and Play screenshots' }).first().click()
      await page.waitForTimeout(900)
      await page.keyboard.press('Escape')
      await page.waitForTimeout(2200)
    },
  },
]

const browser = await chromium.launch()
for (const take of TAKES) {
  const videos = mkdtempSync(join(tmpdir(), 'lab-video-'))
  const context = await browser.newContext({
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: 1,
    recordVideo: { dir: videos, size: { width: 1280, height: 800 } },
  })
  const page = await context.newPage()
  await page.goto(`${LAB}?${take.query}`)
  await page.locator('[data-lab-window]').waitFor()
  await take.act(page)
  await context.close()
  const video = readdirSync(videos).find((one) => one.endsWith('.webm'))
  if (video === undefined) continue
  const [x, y, w, h] = take.crop
  const gif = join(out, `${take.name}.gif`)
  // Two passes: a palette of its own colours, then the GIF in it, so the beige stays beige.
  const filter = `crop=${w}:${h}:${x}:${y},fps=30`
  execFileSync('ffmpeg', [
    '-y',
    '-loglevel',
    'error',
    '-i',
    join(videos, video),
    '-vf',
    `${filter},palettegen=stats_mode=diff`,
    join(videos, 'palette.png'),
  ])
  execFileSync('ffmpeg', [
    '-y',
    '-loglevel',
    'error',
    '-i',
    join(videos, video),
    '-i',
    join(videos, 'palette.png'),
    '-lavfi',
    `${filter}[v];[v][1:v]paletteuse=dither=none`,
    `${gif}.part.gif`,
  ])
  renameSync(`${gif}.part.gif`, gif)
}
await browser.close()
