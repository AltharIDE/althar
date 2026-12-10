// Screenshots of the settings lab, at 1×, into lab/settings/shots (git-ignored), with the lab running on port 6236:
//   node lab/settings/shoot.mjs                      every page in every look
//   node lab/settings/shoot.mjs a-general b-rules    only those (by the start of their names: look-page)
//   node lab/settings/shoot.mjs --check              load every page in every look and say any error, shooting nothing
//   node lab/settings/shoot.mjs a-rules --press=Show  press the first button so named; the shot ends -pressed
//   node lab/settings/shoot.mjs b-rules --press=Show#2 --type="bunx vitest" --as=typed
//                                                    the second so named, then type into the field with the focus (or
//                                                    else the first that says Add…); --as names the shot's end
// Each shot is as tall as its page (up to 2400), so a page is whole in one picture.
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const say = (...words) => process.stdout.write(`${words.join(' ')}\n`)
const args = process.argv.slice(2)
const check = args.includes('--check')
const narrow = args.includes('--narrow')
const press = args.find((one) => one.startsWith('--press='))?.slice('--press='.length)
const typing = args.find((one) => one.startsWith('--type='))?.slice('--type='.length)
const as = args.find((one) => one.startsWith('--as='))?.slice('--as='.length)
const only = args.filter((one) => !one.startsWith('--'))
const wanted = (name) => only.length === 0 || only.some((one) => name.startsWith(one))

const PROJECT = ['general', 'code', 'tasks', 'rules', 'running', 'instructions', 'notes']
// Account is left out: it is behind a flag that's off, and shows the first page.
const ALTHAR = [
  'agents',
  'mcp-servers',
  'skills',
  'instructions',
  'code-hosts',
  'tasks',
  'pull-requests',
  'computers',
  'this-mac',
  'notifications',
  'appearance',
  'editor-and-browser',
  'about',
]
const LOOKS = ['today', 'a', 'b', 'c']

const SHOTS = LOOKS.flatMap((look) => [
  ...PROJECT.map((page) => ({ name: `${look}-${page}`, query: `look=${look}&section=${page}` })),
  ...ALTHAR.map((page) => ({ name: `${look}-althar-${page}`, query: `look=${look}&to=/settings/${page}` })),
])

const browser = await chromium.launch()
for (const shot of SHOTS.filter((one) => wanted(one.name))) {
  const width = narrow ? 880 : 1280
  const page = await browser.newPage({ viewport: { width, height: 800 }, deviceScaleFactor: 1 })
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text().slice(0, 300))
  })
  await page.goto(`http://localhost:6236/?${shot.query}&shot=1${narrow ? '&narrow=1' : ''}`, {
    waitUntil: 'domcontentloaded',
    timeout: 90_000,
  })
  await page.waitForTimeout(1600)
  if (errors.length > 0) say('errors:', shot.name, '\n  ' + [...new Set(errors)].join('\n  '))
  if (check) {
    await page.close()
    continue
  }
  if (press !== undefined) {
    // a name between slashes is a pattern: --press=/^althar /; #2 after it, the second so named
    const [said, nth] = press.split('#')
    const name = said.startsWith('/') ? new RegExp(said.slice(1, -1)) : said
    // a button, or else a choice of one (a colour)
    const button = page.getByRole('button', { name, exact: true })
    const found = (await button.count()) > 0 ? button : page.getByRole('radio', { name, exact: true })
    await found.nth(Number(nth ?? 1) - 1).click()
    await page.waitForTimeout(900)
  }
  if (typing !== undefined) {
    const focused = await page.evaluate(() => document.activeElement?.tagName === 'INPUT')
    if (!focused) await page.locator('input[placeholder^="Add"]').first().click()
    await page.keyboard.type(typing, { delay: 20 })
    await page.waitForTimeout(500)
  }
  // The page scrolls inside the window: as tall as what it holds, the bar's and the lab's bars beside.
  const tall = await page.evaluate(() => {
    const scroller = [...document.querySelectorAll('[data-lab-window] *')].find(
      (one) => one.scrollHeight > one.clientHeight + 4 && getComputedStyle(one).overflowY === 'auto',
    )
    return scroller === undefined ? 0 : scroller.scrollHeight - scroller.clientHeight
  })
  if (tall > 0) {
    await page.setViewportSize({ width, height: Math.min(2400, 800 + tall) })
    await page.waitForTimeout(300)
  }
  const named = as !== undefined ? `${shot.name}-${as}` : press === undefined ? shot.name : `${shot.name}-pressed`
  await page.screenshot({ path: join(out, `${named}.png`) })
  say('shot', named)
  await page.close()
}
await browser.close()
