// Screenshots of the threads lab, into lab/threads/shots (git-ignored), at 1×, with the lab running on port 6214:
//   node lab/threads/shoot.mjs                    every shot below
//   node lab/threads/shoot.mjs a-list c-home      only those
//   node lab/threads/shoot.mjs "name~direction=b&open=th_launch"   any: the address's choices
// Chromium can't start in an agent's sandbox on a Mac: run it outside.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const say = (...words) => process.stdout.write(`${words.join(' ')}\n`)

const SHOTS = [
  ['a-list', 'direction=a&crowd=some&open='],
  ['a-open', 'direction=a&crowd=some&open=th_launch'],
  ['a-many', 'direction=a&crowd=many&open='],
  ['a-none', 'direction=a&crowd=none&open='],
  ['b-roster', 'direction=b&crowd=some&open='],
  ['b-open', 'direction=b&crowd=some&open=th_launch'],
  ['c-home', 'direction=c&crowd=some&open='],
  ['c-open', 'direction=c&crowd=some&open=th_hiring'],
  ['c-many', 'direction=c&crowd=many&open='],
  ['d-page', 'direction=d&crowd=some&open='],
  ['d-open', 'direction=d&crowd=some&open=th_hiring'],
  ['a-dark', 'direction=a&crowd=some&open=&theme=dark'],
  ['b-dark', 'direction=b&crowd=some&open=&theme=dark'],
  ['c-dark', 'direction=c&crowd=some&open=&theme=dark'],
  ['d-dark', 'direction=d&crowd=some&open=&theme=dark'],
  ['a-narrow', 'direction=a&crowd=some&open=&narrow=1', 1000],
  ['b-narrow', 'direction=b&crowd=some&open=&narrow=1', 1000],
  ['c-narrow', 'direction=c&crowd=some&open=&narrow=1', 1000],
  ['d-narrow', 'direction=d&crowd=some&open=&narrow=1', 1000],
]

const asked = process.argv.slice(2)
const custom = asked.filter((one) => one.includes('~')).map((one) => one.split('~'))
const wanted = SHOTS.filter(([name]) => asked.length === 0 || asked.includes(name))

const browser = await chromium.launch()
for (const [name, query, width = 1280] of [...wanted, ...custom]) {
  const page = await browser.newPage({ viewport: { width, height: 800 }, deviceScaleFactor: 1 })
  page.on('pageerror', (error) => say('page error:', error.message))
  await page.goto(`http://localhost:6214/?${query}`, { waitUntil: 'domcontentloaded', timeout: 90_000 })
  await page.waitForSelector('[data-direction]', { timeout: 60_000 })
  await page.waitForTimeout(2500)
  await page.locator('[data-lab-window]').screenshot({ path: join(out, `${name}.png`) })
  say('shot', name)
  await page.close()
}
await browser.close()
