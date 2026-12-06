import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { chromium } from '@playwright/test'

/*
 * Shoots the homes lab (README.md), headless, at 1×, the whole window with
 * the lab's bar under it, into lab/homes/shots: each direction at each moment
 * with 3 homes, then each with 1 and with many, a PC's, and a narrow window,
 * light and dark. Named <direction>-<moment>-<homes>[-pc][-narrow]-<theme>.png.
 *
 *   node lab/homes/shoot.ts [filter]      # e.g. a-, or -many, to shoot only those
 *
 * With the lab running (Homes lab, on port 6171). Chromium can't start in an agent's sandbox on a Mac: run it outside.
 */

const filter = process.argv[2] ?? ''
const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })

const MOMENTS = ['switch', 'switched', 'down', 'asleep', 'connect'] as const
const scenes: { name: string; query: string }[] = []
for (const d of ['a', 'b', 'c']) {
  for (const m of MOMENTS) scenes.push({ name: `${d}-${m}-3`, query: `d=${d}&m=${m}&n=3` })
  scenes.push({ name: `${d}-switch-1`, query: `d=${d}&m=switch&n=1` })
  scenes.push({ name: `${d}-switch-many`, query: `d=${d}&m=switch&n=many` })
  scenes.push({ name: `${d}-switched-many`, query: `d=${d}&m=switched&n=many` })
  scenes.push({ name: `${d}-switch-3-pc`, query: `d=${d}&m=switch&n=3&pc` })
  scenes.push({ name: `${d}-down-3-pc`, query: `d=${d}&m=down&n=3&pc` })
  scenes.push({ name: `${d}-switched-3-narrow`, query: `d=${d}&m=switched&n=3&narrow` })
}

const browser = await chromium.launch()
for (const theme of ['light', 'dark'] as const) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, reducedMotion: 'reduce' })
  for (const scene of scenes) {
    const name = `${scene.name}-${theme}`
    if (!name.includes(filter)) continue
    const page = await context.newPage()
    page.on('pageerror', (error) => console.error(`${name}:`, error.message))
    await page.goto(`http://localhost:${process.env.LAB_PORT ?? '6171'}/?${scene.query}${theme === 'dark' ? '&theme=dark' : ''}`)
    await page.waitForLoadState('networkidle')
    await page.evaluate(() => document.fonts.ready)
    await page.waitForTimeout(700)
    // What a dialog or menu focused as it opened shows no ring or tooltip: the person hasn't pressed a key yet.
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())
    await page.waitForTimeout(150)
    await page.screenshot({ path: join(out, `${name}.png`) })
    await page.close()
    process.stdout.write(`${name}\n`)
  }
  await context.close()
}
await browser.close()
if (filter === '') writeFileSync(join(out, 'done'), new Date().toISOString())
