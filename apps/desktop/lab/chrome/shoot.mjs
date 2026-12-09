// Screenshots of the chrome lab, at 1×, into lab/chrome/shots (git-ignored), with the lab running on port 6196:
//   node lab/chrome/shoot.mjs                 every item, today's and each direction
//   node lab/chrome/shoot.mjs mac merge       only those items' shots (by the start of their names)
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const out = join(import.meta.dirname, 'shots')
mkdirSync(out, { recursive: true })
const say = (...words) => process.stdout.write(`${words.join(' ')}\n`)
const only = process.argv.slice(2)
const wanted = (name) => only.length === 0 || only.some((one) => name.startsWith(one))

/** The bar along the top: This Mac and the tabs. */
const BAR = { x: 0, y: 0, width: 760, height: 44 }

/** Each shot: its name, the address's choices, what's done first, and the part of the window it keeps. */
const SHOTS = [
  ...['today', 'a', 'b', 'c', 'd'].map((d) => ({ name: `1-mac-${d}`, query: `item=mac&mac=${d}`, hover: '[data-lab-chip]', clip: BAR })),
  ...['today', 'a', 'b', 'c'].map((d) => ({ name: `2-merge-${d}`, query: `item=merge&merge=${d}`, element: 'article' })),
  ...['today', 'a'].map((d) => ({ name: `3-full-${d}`, query: `item=full&full=${d}&fs=1`, clip: BAR })),
  ...['today', 'a', 'b', 'c', 'd'].map((d) => ({ name: `4-bar-${d}`, query: `item=bar&bar=${d}` })),
  ...['today', 'a', 'b', 'c'].map((d) => ({
    name: `5-run-${d}`,
    query: `item=run&run=${d}&open=run`,
    clip: { x: 560, y: 44, width: 720, height: 470 },
  })),
  ...['today', 'a', 'b', 'c', 'd', 'e', 'f'].map((d) => ({
    name: `6-artifacts-${d}`,
    query: `item=artifacts&artifacts=${d}`,
    height: 640,
  })),
  { name: '6-artifacts-d-found', query: 'item=artifacts&artifacts=d&q=wrkr', height: 520 },
  { name: '6-artifacts-f-found', query: 'item=artifacts&artifacts=f&q=lpop', height: 520 },
  { name: '6-artifacts-b-found', query: 'item=artifacts&artifacts=b', type: ['input[placeholder*="Find"]', 'wrkr row'], height: 640 },
  ...['today', 'a', 'b', 'c', 'd', 'e', 'f'].map((d) => ({
    name: `7-automations-${d}`,
    query: `item=automations&automations=${d}&autos=1`,
    height: 560,
  })),
  { name: '7-automations-a-two', query: 'item=automations&automations=a&autos=2', height: 640 },
  ...['d', 'e', 'f'].map((d) => ({ name: `7-automations-${d}-two`, query: `item=automations&automations=${d}&autos=2`, height: 640 })),
  { name: '8-settings-today-general', query: 'item=settings&settings=today&section=general' },
  { name: '8-settings-today-tasks', query: 'item=settings&settings=today&section=tasks', height: 1500 },
  { name: '8-settings-today-rules', query: 'item=settings&settings=today&section=rules', height: 2200 },
  { name: '8-settings-today-running', query: 'item=settings&settings=today&section=running', height: 1500 },
  { name: '8-settings-parts', query: 'item=settings&settings=parts&section=general', height: 2160 },
  { name: '8-settings-a-general', query: 'item=settings&settings=a&section=general', height: 900 },
  { name: '8-settings-a-tasks', query: 'item=settings&settings=a&section=tasks', height: 1900 },
  { name: '8-settings-a-rules', query: 'item=settings&settings=a&section=rules', height: 1800 },
  { name: '8-settings-a-running', query: 'item=settings&settings=a&section=running', height: 1150 },
  { name: '8-settings-a-code', query: 'item=settings&settings=a&section=code', height: 1100 },
  { name: '8-settings-a-instructions', query: 'item=settings&settings=a&section=instructions', height: 900 },
  { name: '8-settings-a-notes', query: 'item=settings&settings=a&section=notes', height: 800 },
  { name: '8-settings-a-althar-tasks', query: 'item=settings&settings=a&to=/settings/tasks', height: 1500 },
  { name: '8-settings-a-althar-appearance', query: 'item=settings&settings=a&to=/settings/appearance', height: 1100 },
  { name: '8-settings-b-general', query: 'item=settings&settings=b&section=general', height: 900 },
  { name: '8-settings-b-code', query: 'item=settings&settings=b&section=code', height: 1150 },
  { name: '8-settings-b-tasks', query: 'item=settings&settings=b&section=tasks', height: 1450 },
  { name: '8-settings-b-rules', query: 'item=settings&settings=b&section=rules', height: 1500 },
  { name: '8-settings-b-running', query: 'item=settings&settings=b&section=running', height: 1100 },
  { name: '8-settings-b-althar-tasks', query: 'item=settings&settings=b&to=/settings/tasks', height: 1050 },
  { name: '8-settings-b-althar-appearance', query: 'item=settings&settings=b&to=/settings/appearance', height: 1100 },
]

const browser = await chromium.launch()
for (const shot of SHOTS.filter((one) => wanted(one.name))) {
  const page = await browser.newPage({ viewport: { width: 1280, height: shot.height ?? 800 }, deviceScaleFactor: 1 })
  page.on('pageerror', (error) => say('page error:', shot.name, error.message))
  await page.goto(`http://localhost:6196/?${shot.query}&shot=1`, { waitUntil: 'domcontentloaded', timeout: 90_000 })
  await page.waitForTimeout(2200)
  if (shot.type !== undefined) {
    await page.locator(shot.type[0]).first().fill(shot.type[1])
    await page.waitForTimeout(500)
  }
  if (shot.hover !== undefined) {
    await page.locator(shot.hover).first().hover()
    await page.waitForTimeout(300)
  }
  const path = join(out, `${shot.name}.png`)
  if (shot.element !== undefined) await page.locator(shot.element).first().screenshot({ path })
  else await page.screenshot({ path, ...(shot.clip === undefined ? {} : { clip: shot.clip }) })
  say('shot', shot.name)
  await page.close()
}
await browser.close()
