// Screenshots of the review lab, into lab/review/shots (git-ignored), at 1×, with the lab running on port 6231:
//   node lab/review/shoot.mjs                 every shot below
//   node lab/review/shoot.mjs b-map d-calls   only those
//   node lab/review/shoot.mjs "name~direction=c&at=owe"   any: the address's choices
// Chromium can't start in an agent's sandbox on a Mac: run it outside.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const say = (...words) => process.stdout.write(`${words.join(' ')}\n`)

const SHOTS = [
  ['0-today', 'direction=today'],
  ['a-brief', 'direction=a&at=brief'],
  ['a-chapter', 'direction=a&at=watcher'],
  ['a-ask', 'direction=a&at=watcher', 1280, 'ask'],
  ['b-map', 'direction=b&at=watcher'],
  ['b-before', 'direction=b&at=listening', 1280, 'before'],
  ['c-flow', 'direction=c&at=owe'],
  ['d-calls', 'direction=d'],
  ['e-made', 'direction=e'],
  ['a-dark', 'direction=a&at=watcher&theme=dark'],
  ['b-dark', 'direction=b&at=watcher&theme=dark'],
  ['c-narrow', 'direction=c&at=keep&narrow=1', 1000],
  ['d-narrow', 'direction=d&narrow=1', 1000],
]

const asked = process.argv.slice(2)
const custom = asked.filter((one) => one.includes('~')).map((one) => one.split('~'))
const wanted = SHOTS.filter(([name]) => asked.length === 0 || asked.includes(name))

const browser = await chromium.launch()
for (const [name, query, width = 1280, side] of [...wanted, ...custom]) {
  const page = await browser.newPage({ viewport: { width, height: 800 }, deviceScaleFactor: 1 })
  page.on('pageerror', (error) => say('page error:', error.message))
  // Each shot starts from its address alone, not what the last one kept.
  await page.addInitScript(() => window.localStorage.removeItem('review-lab'))
  // The lab reads a choice's first value: the shot's own, then the defaults.
  await page.goto(`http://localhost:6231/?${query}&theme=light&narrow=0`, { waitUntil: 'domcontentloaded', timeout: 90_000 })
  await page.waitForSelector('[role="dialog"]', { timeout: 60_000 })
  if (side === 'ask') {
    // Line 48 of the watcher, asked why: the answer streams in under it.
    const line = page.locator('[role="dialog"] [data-at]').filter({ hasText: /^48$/ }).first()
    await line.scrollIntoViewIfNeeded()
    await line.click()
    await page.getByRole('button', { name: 'Why this way?' }).click()
    await page.waitForTimeout(4000)
    await page.getByText('Comment to the lead').first().scrollIntoViewIfNeeded()
  } else if (side !== undefined) await page.getByRole('radio', { name: side === 'before' ? 'Before' : 'After' }).click()
  await page.waitForTimeout(2500)
  await page.screenshot({ path: join(out, `${name}.png`) })
  say('shot', name)
  await page.close()
}
await browser.close()
