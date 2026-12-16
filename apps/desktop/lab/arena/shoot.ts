// Shoots the lab's moments at 1×, the app's window only, into lab/arena/shots (the lab running on 6219):
// node lab/arena/shoot.ts [name-prefix…]. Chromium can't start in an agent's sandbox on a Mac; run it outside.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })

/* Each direction's moments; the deal is fixed, so A and D shoot the same each time. */
const SHOTS: ReadonlyArray<readonly [name: string, query: string, width?: number]> = [
  ...(['a', 'b', 'c', 'd'] as const).flatMap((d) => [1, 2, 3, 4, 5].map((m) => [`${d}${m}`, `d=${d}&m=${m}&deal=sol`] as const)),
  ['a3-both', 'd=a&m=3&deal=sol&shown=both'],
  ['a3-phone', 'd=a&m=3&deal=sol&shown=both&size=phone'],
  ['b3-phone', 'd=b&m=3&size=phone'],
  ['b3-hidden', 'd=b&m=3&names=hidden&deal=sol'],
  ['b4-peek', 'd=b&m=4&peek=1'],
  ['b5-two', 'd=b&m=5&pick=two'],
  ['d3-two', 'd=d&m=3&deal=sol&shown=two'],
  ['d3-was', 'd=d&m=3&deal=sol&was=1'],
  ['narrow-a3', 'd=a&m=3&deal=sol&narrow=1', 960],
  ['narrow-b3', 'd=b&m=3&narrow=1', 960],
  ['narrow-c3', 'd=c&m=3&narrow=1', 960],
  ['narrow-d3', 'd=d&m=3&deal=sol&narrow=1', 960],
]

const only = process.argv.slice(2)
const browser = await chromium.launch()
// `node lab/arena/shoot.ts pictures`: the picture kept of each design, for its card among the artifacts.
if (only[0] === 'pictures') {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 0.5 })
  for (const name of ['opus/v1', 'opus/v2', 'opus/v3', 'sol/v1', 'sol/v2', 'sol/v3', 'booking/now']) {
    await page.goto(`http://localhost:6219/entries/${name}.html`)
    await page.waitForTimeout(800)
    await page.screenshot({ path: join(import.meta.dirname, 'entries', `${name}.jpg`), type: 'jpeg', quality: 80 })
  }
  await browser.close()
  process.exit(0)
}
for (const [name, query, width = 1360] of SHOTS) {
  if (only.length > 0 && !only.some((prefix) => name.startsWith(prefix))) continue
  const page = await browser.newPage({ viewport: { width, height: 840 }, deviceScaleFactor: 1 })
  page.on('pageerror', (error) => console.error(name, 'error:', error.message.slice(0, 300)))
  page.on('console', (message) => {
    if (message.type() === 'error') console.error(name, 'console:', message.text().slice(0, 300))
  })
  await page.goto(`http://localhost:6219/?${query}`)
  await page.locator('[data-lab-window]').waitFor()
  // The designs' frames load their type, and what opens comes in.
  await page.waitForTimeout(2500)
  // C ends on what the one not chosen found: its review, open.
  if (name === 'c5') {
    await page
      .locator('[data-lab-window]')
      .getByRole('button', { name: /Review.*fixed/ })
      .click({ timeout: 3000 })
    await page.waitForTimeout(500)
  }
  await page.locator('[data-lab-window]').screenshot({ path: join(out, `${name}.png`) })
  await page.close()
  process.stdout.write(`${name}\n`)
}
await browser.close()
