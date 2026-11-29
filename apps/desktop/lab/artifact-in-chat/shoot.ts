// Shoots the lab's states, at 1×, into lab/artifact-in-chat/shots (the lab running on 6231):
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
  /** Reduced motion, as the system asks: every print as its still. */
  readonly still?: boolean
  /** Only this element, by a selector, rather than the window. */
  readonly only?: string
}

const prints = ['spill', 'press', 'ripple', 'inks', 'rain'] as const

const cards = ['picture', 'marked', 'tile', 'today'] as const

const SHOTS: ReadonlyArray<Shot> = [
  // The board: each card while its chat draws, asks you, and works on your answer; dark and narrow.
  ...cards.flatMap((card) => [1, 2, 3].map((m) => ({ name: `board-${card}-${m}`, query: `w=board&card=${card}&m=${m}` }))),
  ...cards.slice(0, 3).map((card) => ({ name: `board-${card}-2-dark`, query: `w=board&card=${card}&m=2&theme=dark` })),
  ...cards.slice(0, 3).map((card) => ({ name: `board-${card}-3-dark`, query: `w=board&card=${card}&m=3&theme=dark` })),
  ...cards.slice(0, 3).map((card) => ({ name: `board-${card}-2-880`, query: `w=board&card=${card}&m=2&size=880`, width: 880 })),
  // B through the artifact's life, in the coordinator's thread and a lead's, dark and narrow.
  ...[1, 2, 3, 4].map((m) => ({ name: `b${m}-coordinator`, query: `m=${m}` })),
  { name: 'b1-lead', query: 'm=1&w=lead' },
  { name: 'b3-lead', query: 'm=3&w=lead' },
  { name: 'b3-dark', query: 'm=3&theme=dark' },
  { name: 'b3-narrow', query: 'm=3&size=880', width: 960 },
  // Each print: in the room at a large screen, the usual window, the app's narrowest, and a narrow place where the room stacks;
  // dark and still; and small in the thread's picture, wide and narrow.
  ...prints.flatMap((z) => [
    { name: `room-${z}-1920`, query: `w=room&m=1&z=${z}`, width: 1920, height: 1200 },
    { name: `room-${z}-1280`, query: `w=room&m=1&z=${z}` },
    { name: `room-${z}-880`, query: `w=room&m=1&z=${z}&size=880`, width: 880 },
    { name: `room-${z}-720`, query: `w=room&m=1&z=${z}`, width: 720, height: 900 },
    { name: `room-${z}-dark`, query: `w=room&m=1&z=${z}&theme=dark` },
    { name: `room-${z}-still`, query: `w=room&m=1&z=${z}&still=1`, still: true },
    { name: `b1-${z}`, query: `m=1&z=${z}`, only: '[data-item-artifact]' },
    { name: `b1-${z}-880`, query: `m=1&z=${z}&size=880`, width: 880, only: '[data-item-artifact]' },
  ]),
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
  // The thread reads, the print sets.
  await page.waitForTimeout(shot.still === true ? 1500 : 4300)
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
