// Records the drawing looks moving, as GIFs, into lab/artifact-in-chat/shots (the lab running on 6231; ffmpeg on the PATH):
// the room's canvas in each look, light and dark, and A's card in its first minutes.
// node lab/artifact-in-chat/record.ts [name-prefix…]. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { execFileSync } from 'node:child_process'
import { mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'

import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
const videos = join(out, 'video')
mkdirSync(videos, { recursive: true })

interface Take {
  readonly name: string
  readonly query: string
  /** What to keep of the window: a selector, its box. */
  readonly of: string
  readonly seconds: number
  readonly width: number
}

const TAKES: ReadonlyArray<Take> = [
  ...(['x', 'y', 'z'] as const).flatMap((look) => [
    { name: `room-${look}`, query: `w=room&m=1&look=${look}`, of: '[data-lab-drawing]', seconds: 9, width: 720 },
    { name: `room-${look}-dark`, query: `w=room&m=1&look=${look}&theme=dark`, of: '[data-lab-drawing]', seconds: 9, width: 720 },
  ]),
  ...(['x', 'y', 'z'] as const).map((look) => ({
    name: `a1-${look}`,
    query: `d=a&m=1&look=${look}`,
    of: '[data-item-artifact]',
    seconds: 8,
    width: 626,
  })),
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
  const box = await page.locator(take.of).first().boundingBox()
  // From when it is on screen: the look rising, then moving.
  const from = (Date.now() - started) / 1000
  await page.waitForTimeout(take.seconds * 1000)
  const video = page.video()
  await context.close()
  const path = await video?.path()
  if (path === undefined || box === null) continue
  const crop = `crop=${Math.round(box.width)}:${Math.round(box.height)}:${Math.round(box.x)}:${Math.round(box.y)}`
  const gif = join(out, `${take.name}.gif`)
  execFileSync(
    'ffmpeg',
    [
      '-y',
      '-ss',
      String(from.toFixed(2)),
      '-t',
      String(take.seconds - 0.5),
      '-i',
      path,
      '-vf',
      `${crop},fps=15,scale=${take.width}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128[p];[b][p]paletteuse=dither=bayer:bayer_scale=4`,
      '-loop',
      '0',
      gif,
    ],
    { stdio: 'ignore' },
  )
  rmSync(path)
}
await browser.close()
