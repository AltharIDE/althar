// Shoots the lab's states, at 1×, the app's window only, into lab/artifact-in-chat/shots (the lab running on 6231):
// node lab/artifact-in-chat/shoot.ts [name-prefix…]. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })

interface Shot {
  readonly name: string
  readonly query: string
  readonly width?: number
  readonly height?: number
  /** Reduced motion, as the system asks: every look as its still. */
  readonly still?: boolean
  /** Only this element, by a selector, rather than the window. */
  readonly only?: string
  /** A press before the shot, by a button's words. */
  readonly click?: string
}

const directions = ['a', 'b', 'c', 'd'] as const
const SHOTS: ReadonlyArray<Shot> = [
  // Each direction through the artifact's life, in the coordinator's thread.
  ...directions.flatMap((d) => [1, 2, 3, 4].map((m) => ({ name: `${d}${m}-coordinator`, query: `d=${d}&m=${m}` }))),
  // A lead's thread.
  ...directions.flatMap((d) => [1, 3].map((m) => ({ name: `${d}${m}-lead`, query: `d=${d}&m=${m}&w=lead` }))),
  // Dark and narrow.
  ...directions.map((d) => ({ name: `${d}3-dark`, query: `d=${d}&m=3&theme=dark` })),
  ...directions.map((d) => ({ name: `${d}3-narrow`, query: `d=${d}&m=3&narrow=1`, width: 960 })),
  // The room: its first minutes, a look each, light and dark, moving and still; then published.
  ...(['x', 'y', 'z'] as const).flatMap((look) => [
    { name: `room-${look}`, query: `w=room&m=1&look=${look}` },
    { name: `room-${look}-dark`, query: `w=room&m=1&look=${look}&theme=dark` },
    { name: `room-${look}-still`, query: `w=room&m=1&look=${look}&still=1`, still: true },
  ]),
  { name: 'room-v2', query: 'w=room&m=3' },
  { name: 'room-talk', query: 'w=room&m=4' },
  // The thread's first minutes in each look, A's card.
  ...(['y', 'z'] as const).map((look) => ({ name: `a1-${look}`, query: `d=a&m=1&look=${look}` })),
  ...(['y', 'z'] as const).map((look) => ({ name: `d1-${look}`, query: `d=d&m=1&look=${look}` })),
]

const only = process.argv.slice(2)

const browser = await chromium.launch()
for (const shot of SHOTS) {
  if (only.length > 0 && !only.some((prefix) => shot.name.startsWith(prefix))) continue
  const page = await browser.newPage({
    viewport: { width: shot.width ?? 1280, height: shot.height ?? 800 },
    deviceScaleFactor: 1,
    reducedMotion: shot.still === true ? 'reduce' : 'no-preference',
  })
  await page.goto(`http://localhost:6231/?${shot.query}`)
  await page.locator('[data-lab-window]').waitFor()
  // The thread reads, the look rises, a peek grows in.
  await page.waitForTimeout(3200)
  if (shot.click !== undefined) {
    await page.getByRole('button', { name: shot.click, exact: true }).first().click()
    await page.waitForTimeout(800)
  }
  // CLIP=x,y,w,h takes only that part of the window, for a quick look.
  const clip = process.env.CLIP?.split(',').map(Number)
  if (clip !== undefined && clip.length === 4)
    await page.screenshot({ path: join(out, `${shot.name}.png`), clip: { x: clip[0]!, y: clip[1]!, width: clip[2]!, height: clip[3]! } })
  else {
    const target = shot.only === undefined ? page.locator('[data-lab-window]') : page.locator(shot.only).first()
    await target.screenshot({ path: join(out, `${shot.name}.png`) })
  }
  await page.close()
}
await browser.close()
