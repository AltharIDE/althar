// Records the prints moving, as GIFs, into lab/artifact-in-chat/shots (the lab running on 6231; ffmpeg on the PATH): each
// print in the room's canvas, one laying itself out again as the room's chat column is dragged, and the thread's picture.
// node lab/artifact-in-chat/record.ts [name-prefix…]. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { execFileSync } from 'node:child_process'
import { mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'

import { chromium, type Page } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
const videos = join(out, 'video')
mkdirSync(videos, { recursive: true })

interface Take {
  readonly name: string
  readonly query: string
  /** What to keep of the window: a selector, its box; or the whole window. */
  readonly of: string | null
  readonly seconds: number
  /** The GIF's width. */
  readonly width: number
  /** What is done while it records. */
  readonly play?: (page: Page) => Promise<void>
}

const prints = ['spill', 'press', 'ripple', 'inks', 'rain'] as const

/** Drags the room's chat column wider, then narrower, then back: the print lays itself out again as its canvas changes. */
const dragChat = async (page: Page) => {
  const handle = page.locator('[aria-label="Width of its chat"]').first()
  const box = await handle.boundingBox()
  if (box === null) return
  const y = box.y + box.height / 2
  let x = box.x + box.width / 2
  await page.waitForTimeout(1800)
  await page.mouse.move(x, y)
  await page.mouse.down()
  for (const to of [700, 300, 380]) {
    const steps = 40
    const from = x
    for (let i = 1; i <= steps; i++) {
      await page.mouse.move(from + ((to - from) * i) / steps, y)
      await page.waitForTimeout(30)
    }
    x = to
    await page.waitForTimeout(900)
  }
  await page.mouse.up()
}

/** Answers its chat's question on the card, B: the card goes from Needs you to Running at once. */
const answerB = async (page: Page) => {
  await page.waitForTimeout(1800)
  await page.locator('[data-move="t_shots_chat"]').getByRole('button', { name: 'B', exact: true }).click()
}

const TAKES: ReadonlyArray<Take> = [
  ...(['picture', 'marked', 'tile'] as const).map((card) => ({
    name: `board-${card}-answer`,
    query: `w=board&card=${card}&m=2`,
    of: null,
    seconds: 7,
    width: 900,
    play: answerB,
  })),
  ...prints.map((z) => ({ name: `room-${z}`, query: `w=room&m=1&z=${z}`, of: '[data-lab-drawing]', seconds: 9, width: 720 })),
  ...prints.map((z) => ({
    name: `room-${z}-dark`,
    query: `w=room&m=1&z=${z}&theme=dark`,
    of: '[data-lab-drawing]',
    seconds: 9,
    width: 720,
  })),
  { name: 'resize-spill', query: 'w=room&m=1&z=spill', of: null, seconds: 9, width: 900, play: dragChat },
  { name: 'resize-ripple', query: 'w=room&m=1&z=ripple', of: null, seconds: 9, width: 900, play: dragChat },
  ...prints.map((z) => ({ name: `b1-${z}`, query: `m=1&z=${z}`, of: '[data-item-artifact]', seconds: 8, width: 640 })),
]

const only = process.argv.slice(2)
const browser = await chromium.launch()
for (const take of TAKES) {
  if (only.length > 0 && !only.some((prefix) => take.name.startsWith(prefix))) continue
  const context = await browser.newContext({
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: 1,
    recordVideo: { dir: videos, size: { width: 1280, height: 800 } },
  })
  const page = await context.newPage()
  const started = Date.now()
  await page.goto(`http://localhost:6231/?${take.query}`)
  await page.locator('[data-lab-window]').waitFor()
  const box = take.of === null ? await page.locator('[data-lab-window]').boundingBox() : await page.locator(take.of).first().boundingBox()
  // From when it is on screen.
  const from = (Date.now() - started) / 1000
  await Promise.all([page.waitForTimeout(take.seconds * 1000), take.play?.(page)])
  const video = page.video()
  await context.close()
  const path = await video?.path()
  if (path === undefined || box === null) continue
  const crop = `crop=${Math.round(box.width)}:${Math.round(box.height)}:${Math.round(box.x)}:${Math.round(box.y)}`
  execFileSync(
    'ffmpeg',
    [
      '-y',
      '-ss',
      from.toFixed(2),
      '-t',
      String(take.seconds - 0.5),
      '-i',
      path,
      '-vf',
      `${crop},fps=15,scale=${take.width}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128[p];[b][p]paletteuse=dither=bayer:bayer_scale=4`,
      '-loop',
      '0',
      join(out, `${take.name}.gif`),
    ],
    { stdio: 'ignore' },
  )
  rmSync(path)
}
await browser.close()
